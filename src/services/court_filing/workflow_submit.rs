//! Filing execution, disconnect-safe spawned send, immediate protocol persistence,
//! and atomic finalization (#212, #436, #457, ADR 0079).

use std::time::Duration;

use laravel::db;
use sha2::{Digest, Sha256};

use crate::models::{FilingAttempt, FilingPackage, LEVEL_SIGILOSO, LegalCase, User};
use crate::services::court_filing::workflow_claim::{ClaimedSubmission, prepare_filing_request};
use crate::services::court_filing::workflow_errors::{ErrorAttemptCtx, handle_filer_error, revert_submitting_status};
use crate::services::court_filing::workflow_protocol::{
    ProtocolSaveState, double_db_protocol_loss_error, persist_claimed_protocol, validate_and_encrypt_protocol,
    validate_filed_at,
};
use crate::services::court_filing::workflow_receipt::{
    DeadlineFilingPlan, FiledRecord, FinalizedFiling, finalize_filed_tx, prepare_deadline_precheck,
};
use crate::services::court_filing::workflow_recovery::{LateReplyInput, record_late_reply};
use crate::services::court_filing::workflow_storage::{ReceiptStorage, VaultReceiptStorage};
use crate::services::court_filing::{CourtFiler, CourtFilerError, FilingSubmissionResult, ManualReceiptInput};

/// Upper bound for `filer.submit(...)` — well below `STALE_SUBMITTING_MINUTES` (5 min = 300 s)
/// so a stalled call transitions to `handoff_required` cleanly instead of racing the sweep.
pub const SUBMIT_TIMEOUT_SECS: u64 = 90;

/// Upper bound for uploading the court's receipt object to storage after a valid protocol is saved.
pub const RECEIPT_STORAGE_TIMEOUT_SECS: u64 = 30;

pub enum SubmitOutcome {
    Filed {
        package: FilingPackage,
        attempt: FilingAttempt,
        filing_proof_id: Option<i64>,
        receipt_vault_document_id: Option<i64>,
        manifest_drifted: bool,
    },
    HandoffRequired {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
        secondary_protocol: Option<String>,
        court_message: Option<String>,
    },
    AlreadyFiledLateReply {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
        matches_existing: bool,
    },
    Failed {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
    },
}

struct SubmissionCtx<'a> {
    package: &'a FilingPackage,
    legal_case: &'a LegalCase,
    actor: &'a User,
    storage_timeout: Duration,
    storage: &'a dyn ReceiptStorage,
}

struct VerifiedReply<'a> {
    result: &'a FilingSubmissionResult,
    protocol_plain: &'a str,
    protocol_encrypted: String,
    receipt_sha256: String,
}

pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    submit_filing_with_storage(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        Duration::from_secs(SUBMIT_TIMEOUT_SECS),
        Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
        &VaultReceiptStorage,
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
    submit_filing_with_storage(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        submit_timeout,
        Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
        &VaultReceiptStorage,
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
    submit_filing_with_storage(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        submit_timeout,
        storage_timeout,
        &VaultReceiptStorage,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn submit_filing_with_storage(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
    storage_timeout: Duration,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    if let Some(ref receipt) = manual_receipt {
        validate_filed_at(receipt.filed_at)?;
    }
    let claimed = prepare_filing_request(
        package,
        actor,
        expected_revision,
        filer.channel(),
        filer.credential_id(),
        manual_receipt,
    )
    .await?;
    run_claimed_submission(
        package,
        legal_case,
        actor,
        claimed,
        filer,
        submit_timeout,
        storage_timeout,
        storage,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_claimed_submission(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: ClaimedSubmission,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
    storage_timeout: Duration,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    let ctx = SubmissionCtx {
        package,
        legal_case,
        actor,
        storage_timeout,
        storage,
    };
    match tokio::time::timeout(submit_timeout, filer.submit(&claimed.request)).await {
        Ok(Ok(result)) => Box::pin(complete_filed_submission(&ctx, claimed, result)).await,
        Ok(Err(err)) => handle_filer_error_preserving_protocol(package, legal_case, actor, &claimed, err).await,
        Err(_) => {
            let err = CourtFilerError::handoff("submit_timeout");
            handle_filer_error(package, actor, error_ctx(&claimed, None, None, false, None), err).await
        }
    }
}

async fn handle_filer_error_preserving_protocol(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: &ClaimedSubmission,
    mut err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    if legal_case.is_sealed || legal_case.confidentiality_level == LEVEL_SIGILOSO {
        err.court_message = None;
    }
    let raw_proto = err.protocol_number.clone();
    let secondary = err.secondary_protocol.clone();
    let unconfirmed = err.protocol_unconfirmed;
    if let Some(ref raw) = raw_proto
        && let Ok((plain, enc)) = validate_and_encrypt_protocol(raw)
    {
        let ctx = error_ctx(claimed, Some(plain), Some(&enc), unconfirmed, secondary.as_deref());
        return handle_filer_error(package, actor, ctx, err).await;
    }
    let ctx = error_ctx(claimed, None, None, false, secondary.as_deref());
    handle_filer_error(package, actor, ctx, err).await
}

fn error_ctx<'a>(
    claimed: &'a ClaimedSubmission,
    protocol_plain: Option<&'a str>,
    protocol_encrypted: Option<&'a str>,
    protocol_unconfirmed: bool,
    secondary_protocol_plain: Option<&'a str>,
) -> ErrorAttemptCtx<'a> {
    ErrorAttemptCtx {
        claimed_revision: claimed.claimed_revision,
        previous_status: &claimed.previous_status,
        channel: claimed.channel,
        protocol_plain,
        protocol_encrypted,
        protocol_unconfirmed,
        secondary_protocol_plain,
    }
}

async fn complete_filed_submission(
    ctx: &SubmissionCtx<'_>,
    mut claimed: ClaimedSubmission,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    let (protocol_plain, protocol_encrypted) = match validate_and_encrypt_protocol(&result.protocol_number) {
        Ok(pair) => pair,
        Err((code, err)) => return handle_post_submit_failure(ctx, &claimed, code, err, None, None).await,
    };
    let reply = VerifiedReply {
        result: &result,
        protocol_plain,
        protocol_encrypted,
        receipt_sha256: hex::encode(Sha256::digest(&result.receipt_bytes)),
    };
    if let Some(late) = save_claimed_protocol_or_late_reply(ctx, &mut claimed, &reply).await? {
        return Ok(late);
    }
    if let Err(err) = validate_filed_at(result.filed_at) {
        return fail_with_reply(ctx, &claimed, "invalid_court_timestamp", err, &reply).await;
    }
    persist_and_finalize(ctx, &claimed, &reply).await
}

async fn save_claimed_protocol_or_late_reply(
    ctx: &SubmissionCtx<'_>,
    claimed: &mut ClaimedSubmission,
    reply: &VerifiedReply<'_>,
) -> laravel::Result<Option<SubmitOutcome>> {
    if claimed.channel == "manual" {
        return Ok(None);
    }
    let res = persist_claimed_protocol(
        ctx.package.firm_id,
        ctx.package.id,
        ctx.actor.id,
        claimed.claimed_revision,
        reply.protocol_plain,
        &reply.protocol_encrypted,
    )
    .await;
    match res {
        Ok(ProtocolSaveState::Saved(new_rev)) => {
            claimed.claimed_revision = new_rev;
            Ok(None)
        }
        Ok(ProtocolSaveState::ClaimLost) => Ok(Some(record_late_from_reply(ctx, claimed, reply).await?)),
        Err(_) => match record_late_from_reply(ctx, claimed, reply).await {
            Ok(outcome) => Ok(Some(outcome)),
            Err(_) => {
                tracing::error!(
                    package_id = ctx.package.id,
                    "both protocol persistence writes failed after court replied"
                );
                Err(double_db_protocol_loss_error(reply.protocol_plain))
            }
        },
    }
}

async fn record_late_from_reply(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    reply: &VerifiedReply<'_>,
) -> laravel::Result<SubmitOutcome> {
    let input = LateReplyInput {
        channel: claimed.channel,
        protocol_plain: reply.protocol_plain,
        protocol_encrypted: &reply.protocol_encrypted,
        receipt_sha256: &reply.receipt_sha256,
        result: Some(reply.result),
        storage_timeout: ctx.storage_timeout,
    };
    record_late_reply(ctx.package, ctx.legal_case, ctx.actor, input, ctx.storage).await
}

async fn persist_and_finalize(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    reply: &VerifiedReply<'_>,
) -> laravel::Result<SubmitOutcome> {
    let precheck = match prepare_deadline_precheck(
        ctx.package.firm_id,
        ctx.package.deadline_id,
        ctx.legal_case,
        reply.result.filed_at,
    )
    .await
    {
        Ok(pre) => pre,
        Err(err) => return fail_with_reply(ctx, claimed, "finalize_filed_failed_after_submit", err, reply).await,
    };
    let (proof_id, vault_doc_id) = match store_filing_receipt_for(ctx, reply.result).await {
        Ok(ids) => ids,
        Err(err) => return fail_with_reply(ctx, claimed, "receipt_storage_failed_after_submit", err, reply).await,
    };
    let plan = precheck.and_then(|pre| proof_id.map(|pid| pre.into_plan(pid)));
    let record = FiledRecord {
        channel: claimed.channel,
        protocol_plain: reply.protocol_plain,
        protocol_encrypted: &reply.protocol_encrypted,
        receipt_sha256: &reply.receipt_sha256,
        filed_at: reply.result.filed_at,
        filing_proof_id: proof_id,
        receipt_vault_document_id: vault_doc_id,
        manifest_drifted: claimed.manifest_drifted,
        manifest_verification: claimed.manifest_verification,
    };
    finalize_filed_outcome(ctx, claimed, record, plan.as_ref()).await
}

async fn store_filing_receipt_for(
    ctx: &SubmissionCtx<'_>,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    ctx.storage
        .store_filing_receipt(
            ctx.package.firm_id,
            ctx.package.deadline_id,
            ctx.legal_case,
            ctx.actor,
            result,
            ctx.storage_timeout,
        )
        .await
}

async fn fail_with_reply(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    code: &'static str,
    err: laravel::Error,
    reply: &VerifiedReply<'_>,
) -> laravel::Result<SubmitOutcome> {
    handle_post_submit_failure(
        ctx,
        claimed,
        code,
        err,
        Some(reply.protocol_plain),
        Some(&reply.protocol_encrypted),
    )
    .await
}

async fn handle_post_submit_failure(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    handoff_code: &'static str,
    manual_err: laravel::Error,
    protocol_plain: Option<&str>,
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
        error_ctx(claimed, protocol_plain, protocol_encrypted, false, None),
        CourtFilerError::handoff(handoff_code),
    )
    .await
}

async fn finalize_filed_outcome(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    record: FiledRecord<'_>,
    plan: Option<&DeadlineFilingPlan>,
) -> laravel::Result<SubmitOutcome> {
    let finalized = match run_finalize_tx(ctx, claimed.claimed_revision, &record, plan).await {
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
        manifest_drifted: record.manifest_drifted,
    })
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
    if claimed.channel == "manual" {
        return handle_post_submit_failure(
            ctx,
            claimed,
            "finalize_filed_failed_after_submit",
            err,
            Some(record.protocol_plain),
            Some(record.protocol_encrypted),
        )
        .await;
    }
    let input = LateReplyInput {
        channel: claimed.channel,
        protocol_plain: record.protocol_plain,
        protocol_encrypted: record.protocol_encrypted,
        receipt_sha256: record.receipt_sha256,
        result: None,
        storage_timeout: ctx.storage_timeout,
    };
    record_late_reply(ctx.package, ctx.legal_case, ctx.actor, input, ctx.storage).await
}
