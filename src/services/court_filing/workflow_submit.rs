//! Filing execution, immediate protocol persistence, and atomic finalization (#212, #436, ADR 0079).

use std::time::Duration;

use laravel::crypt;
use laravel::db;
use laravel::time::{Timestamp, ToSpan};
use sha2::{Digest, Sha256};

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::STATUS_SUBMITTING;
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User};
use crate::services::court_filing::workflow_claim::{ClaimedSubmission, prepare_filing_request};
use crate::services::court_filing::workflow_errors::{ErrorAttemptCtx, handle_filer_error, revert_submitting_status};
use crate::services::court_filing::workflow_helpers::lock_package;
use crate::services::court_filing::workflow_receipt::{
    DeadlineFilingPlan, FiledRecord, FinalizedFiling, finalize_filed_tx, prepare_deadline_filing_plan,
    store_receipt_files,
};
use crate::services::court_filing::workflow_recovery::{LateReplyInput, record_late_reply_for_unfiled};
use crate::services::court_filing::{CourtFiler, CourtFilerError, FilingSubmissionResult, ManualReceiptInput};

/// Upper bound for `filer.submit(...)` — well below `STALE_SUBMITTING_MINUTES` (5 min = 300 s)
/// so a stalled call transitions to `handoff_required` cleanly instead of racing the sweep.
pub const SUBMIT_TIMEOUT_SECS: u64 = 90;

/// Upper bound for persisting the court's receipt files in Vault after a valid protocol is saved.
pub const RECEIPT_STORAGE_TIMEOUT_SECS: u64 = 30;

pub enum SubmitOutcome {
    Filed {
        package: FilingPackage,
        attempt: FilingAttempt,
        filing_proof_id: Option<i64>,
        receipt_vault_document_id: Option<i64>,
    },
    HandoffRequired {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
    },
    Failed {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
    },
}

enum ProtocolSaveState {
    Saved(i64),
    ClaimLost,
}

struct SubmissionCtx<'a> {
    package: &'a FilingPackage,
    legal_case: &'a LegalCase,
    actor: &'a User,
    storage_timeout: Duration,
}
pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    submit_filing_with_timeouts(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        Duration::from_secs(SUBMIT_TIMEOUT_SECS),
        Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
    )
    .await
}

pub async fn submit_filing_with_timeout(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
) -> laravel::Result<SubmitOutcome> {
    submit_filing_with_timeouts(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        submit_timeout,
        Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn submit_filing_with_timeouts(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
    storage_timeout: Duration,
) -> laravel::Result<SubmitOutcome> {
    if let Some(ref receipt) = manual_receipt {
        validate_filed_at(receipt.filed_at)?;
    }
    let claimed = prepare_filing_request(
        package,
        legal_case.is_sealed,
        actor,
        expected_revision,
        filer.channel(),
        manual_receipt,
    )
    .await?;
    let ctx = SubmissionCtx {
        package,
        legal_case,
        actor,
        storage_timeout,
    };
    match tokio::time::timeout(submit_timeout, filer.submit(&claimed.request)).await {
        Ok(Ok(result)) => Box::pin(complete_filed_submission(&ctx, claimed, result)).await,
        Ok(Err(err)) => handle_filer_error(package, actor, error_ctx(&claimed, None), err).await,
        Err(_) => {
            let err = CourtFilerError::handoff("submit_timeout");
            handle_filer_error(package, actor, error_ctx(&claimed, None), err).await
        }
    }
}

fn error_ctx<'a>(claimed: &'a ClaimedSubmission, protocol_encrypted: Option<&'a str>) -> ErrorAttemptCtx<'a> {
    ErrorAttemptCtx {
        claimed_revision: claimed.claimed_revision,
        previous_status: &claimed.previous_status,
        channel: claimed.channel,
        protocol_encrypted,
    }
}

fn validate_filed_at(filed_at: Timestamp) -> laravel::Result<()> {
    if filed_at > laravel::now().timestamp() + 1.minute() {
        return Err(invalid(
            "filed_at",
            "A data e hora do protocolo não podem estar no futuro.",
        ));
    }
    Ok(())
}

fn validate_protocol_number(raw: &str) -> laravel::Result<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return Err(invalid(
            "protocol_number",
            "Informe um número de protocolo válido (até 120 caracteres).",
        ));
    }
    Ok(trimmed)
}
async fn complete_filed_submission(
    ctx: &SubmissionCtx<'_>,
    mut claimed: ClaimedSubmission,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    let protocol_encrypted = match validate_and_encrypt_protocol(&result.protocol_number) {
        Ok(enc) => enc,
        Err((code, err)) => return handle_post_submit_failure(ctx, &claimed, code, err, None).await,
    };
    let receipt_sha256 = hex::encode(Sha256::digest(&result.receipt_bytes));
    let filed_at_res = validate_filed_at(result.filed_at);

    if let Some(late) = save_claimed_protocol_or_late_reply(
        ctx,
        &mut claimed,
        &result,
        &protocol_encrypted,
        &receipt_sha256,
        filed_at_res.is_ok(),
    )
    .await?
    {
        return Ok(late);
    }
    if let Err(err) = filed_at_res {
        let code = "invalid_court_timestamp";
        return handle_post_submit_failure(ctx, &claimed, code, err, Some(&protocol_encrypted)).await;
    }
    persist_and_finalize(ctx, &claimed, &result, &protocol_encrypted, &receipt_sha256).await
}

async fn save_claimed_protocol_or_late_reply(
    ctx: &SubmissionCtx<'_>,
    claimed: &mut ClaimedSubmission,
    result: &FilingSubmissionResult,
    protocol_encrypted: &str,
    receipt_sha256: &str,
    allow_deadline_proof: bool,
) -> laravel::Result<Option<SubmitOutcome>> {
    if claimed.channel == "manual" {
        return Ok(None);
    }
    let state = persist_claimed_protocol(
        ctx.package.firm_id,
        ctx.package.id,
        claimed.claimed_revision,
        protocol_encrypted,
    )
    .await?;
    match state {
        ProtocolSaveState::Saved(new_rev) => {
            claimed.claimed_revision = new_rev;
            Ok(None)
        }
        ProtocolSaveState::ClaimLost => {
            let input = LateReplyInput {
                channel: claimed.channel,
                protocol_encrypted,
                receipt_sha256,
                result: Some(result),
                allow_deadline_proof,
                stored_ids: None,
                storage_timeout: ctx.storage_timeout,
            };
            record_late_reply_for_unfiled(ctx.package, ctx.legal_case, ctx.actor, input).await
        }
    }
}

fn validate_and_encrypt_protocol(raw: &str) -> Result<String, (&'static str, laravel::Error)> {
    let protocol_trimmed = validate_protocol_number(raw).map_err(|err| ("missing_protocol_number", err))?;
    crypt::encrypt_string(protocol_trimmed).map_err(|err| ("protocol_encrypt_failed", err))
}

/// Persists `protocol_number_encrypted` on the claimed `submitting` row in its own transaction
/// BEFORE any receipt storage runs, so a crash or timeout during storage never loses the protocol.
async fn persist_claimed_protocol(
    firm_id: i64,
    package_id: i64,
    claimed_revision: i64,
    protocol_encrypted: &str,
) -> laravel::Result<ProtocolSaveState> {
    db::transaction(async |tx| {
        let locked = lock_package(tx, firm_id, package_id).await?;
        if locked.status != STATUS_SUBMITTING || locked.revision != claimed_revision {
            return Ok(ProtocolSaveState::ClaimLost);
        }
        tx.query(
            "UPDATE filing_packages
             SET protocol_number_encrypted = $1, revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(protocol_encrypted)
        .bind(firm_id)
        .bind(package_id)
        .update()
        .await?;
        Ok(ProtocolSaveState::Saved(claimed_revision + 1))
    })
    .await
}

async fn persist_and_finalize(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    result: &FilingSubmissionResult,
    protocol_encrypted: &str,
    receipt_sha256: &str,
) -> laravel::Result<SubmitOutcome> {
    let (filing_proof_id, receipt_vault_document_id) = match store_receipt_bounded(ctx, result).await {
        Ok(ids) => ids,
        Err(err) => {
            let code = "receipt_storage_failed_after_submit";
            return handle_post_submit_failure(ctx, claimed, code, err, Some(protocol_encrypted)).await;
        }
    };
    let record = FiledRecord {
        channel: claimed.channel,
        protocol_encrypted,
        receipt_sha256,
        filed_at: result.filed_at,
        filing_proof_id,
        receipt_vault_document_id,
    };
    finalize_filed_outcome(ctx, claimed, record).await
}

async fn store_receipt_bounded(
    ctx: &SubmissionCtx<'_>,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let future = Box::pin(store_receipt_files(
        ctx.package.firm_id,
        ctx.package.deadline_id,
        ctx.legal_case,
        ctx.actor,
        result,
    ));
    match tokio::time::timeout(ctx.storage_timeout, future).await {
        Ok(res) => res,
        Err(_) => Err(laravel::abort_with(
            504,
            "Tempo esgotado ao arquivar o comprovante de protocolo.",
        )),
    }
}

async fn handle_post_submit_failure(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    handoff_code: &'static str,
    manual_err: laravel::Error,
    protocol_encrypted: Option<&str>,
) -> laravel::Result<SubmitOutcome> {
    if claimed.channel == "manual" {
        let _ = revert_submitting_status(
            ctx.package.firm_id,
            ctx.package.id,
            claimed.claimed_revision,
            &claimed.previous_status,
        )
        .await;
        return Err(manual_err);
    }
    handle_filer_error(
        ctx.package,
        ctx.actor,
        error_ctx(claimed, protocol_encrypted),
        CourtFilerError::handoff(handoff_code),
    )
    .await
}

async fn finalize_filed_outcome(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    record: FiledRecord<'_>,
) -> laravel::Result<SubmitOutcome> {
    let plan = match prepare_plan(ctx, &record).await {
        Ok(plan) => plan,
        Err(err) => {
            let code = "finalize_filed_failed_after_submit";
            return handle_post_submit_failure(ctx, claimed, code, err, Some(record.protocol_encrypted)).await;
        }
    };
    let finalized = match run_finalize_tx(ctx, claimed.claimed_revision, &record, plan.as_ref()).await {
        Ok(done) => done,
        Err(err) => return recover_finalize_failure(ctx, claimed, &record, err).await,
    };
    if let Some(ref dl) = finalized.advanced_deadline {
        let _ = crate::services::notifications::events::notify_deadline_filed(dl, ctx.legal_case, ctx.actor.id).await;
    }
    Ok(SubmitOutcome::Filed {
        package: finalized.package,
        attempt: finalized.attempt,
        filing_proof_id: record.filing_proof_id,
        receipt_vault_document_id: record.receipt_vault_document_id,
    })
}

async fn prepare_plan(
    ctx: &SubmissionCtx<'_>,
    record: &FiledRecord<'_>,
) -> laravel::Result<Option<DeadlineFilingPlan>> {
    prepare_deadline_filing_plan(
        ctx.package.firm_id,
        ctx.package.deadline_id,
        ctx.legal_case,
        record.filing_proof_id,
        record.filed_at,
    )
    .await
}

async fn run_finalize_tx(
    ctx: &SubmissionCtx<'_>,
    claimed_revision: i64,
    record: &FiledRecord<'_>,
    deadline_plan: Option<&DeadlineFilingPlan>,
) -> laravel::Result<FinalizedFiling> {
    db::transaction(async |tx| {
        finalize_filed_tx(
            tx,
            ctx.package.firm_id,
            ctx.package.id,
            ctx.actor.id,
            claimed_revision,
            record,
            deadline_plan,
        )
        .await
    })
    .await
}

async fn recover_finalize_failure(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    record: &FiledRecord<'_>,
    err: laravel::Error,
) -> laravel::Result<SubmitOutcome> {
    let input = LateReplyInput {
        channel: claimed.channel,
        protocol_encrypted: record.protocol_encrypted,
        receipt_sha256: record.receipt_sha256,
        result: None,
        allow_deadline_proof: false,
        stored_ids: Some((record.filing_proof_id, record.receipt_vault_document_id)),
        storage_timeout: ctx.storage_timeout,
    };
    if let Some(late) = record_late_reply_for_unfiled(ctx.package, ctx.legal_case, ctx.actor, input).await? {
        return Ok(late);
    }
    let code = "finalize_filed_failed_after_submit";
    handle_post_submit_failure(ctx, claimed, code, err, Some(record.protocol_encrypted)).await
}
