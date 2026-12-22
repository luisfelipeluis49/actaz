//! Filing execution & atomic submission claim for `CourtFiler` (#212, ADR 0015 & ADR 0079).

use std::time::Duration;

use laravel::crypt;
use laravel::db;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::filing_package::STATUS_SUBMITTING;
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User};
use crate::services::court_filing::workflow_claim::{
    ClaimedSubmission, prepare_filing_request, validate_filed_at, validate_protocol_number,
};
use crate::services::court_filing::workflow_helpers::log_package_event;
use crate::services::court_filing::workflow_receipt::{
    FiledRecord, advance_linked_deadline_after_filed, finalize_filed_tx, store_receipt_files,
};
use crate::services::court_filing::workflow_recovery::{
    ErrorAttemptCtx, handle_filer_error, record_late_reply_on_handoff, revert_submitting_status,
};
use crate::services::court_filing::{CourtFiler, CourtFilerError, FilingSubmissionResult, ManualReceiptInput};

/// Upper bound for `filer.submit(...)` — well below `STALE_SUBMITTING_MINUTES` (5 min = 300 s)
/// so a stalled call transitions to `handoff_required` cleanly instead of racing the sweep.
pub const SUBMIT_TIMEOUT_SECS: u64 = 90;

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

pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    submit_filing_with_timeout(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        Duration::from_secs(SUBMIT_TIMEOUT_SECS),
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
    timeout: Duration,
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

    match tokio::time::timeout(timeout, filer.submit(&claimed.request)).await {
        Ok(Ok(result)) => Box::pin(complete_filed_submission(package, legal_case, actor, &claimed, result)).await,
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

async fn complete_filed_submission(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: &ClaimedSubmission,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    let protocol_encrypted = match validate_and_encrypt_protocol(&result.protocol_number) {
        Ok(enc) => enc,
        Err((code, err)) => return handle_post_submit_failure(package, actor, claimed, code, err, None).await,
    };
    if let Err(err) = validate_filed_at(result.filed_at) {
        let code = "invalid_court_timestamp";
        return handle_post_submit_failure(package, actor, claimed, code, err, Some(&protocol_encrypted)).await;
    }
    let receipt_sha256 = hex::encode(Sha256::digest(&result.receipt_bytes));
    if !is_claim_still_active(package.firm_id, package.id, claimed.claimed_revision).await?
        && let Some(late) =
            record_late_reply_on_handoff(package, actor, claimed.channel, &protocol_encrypted, &receipt_sha256).await?
    {
        return Ok(late);
    }
    persist_and_finalize(
        package,
        legal_case,
        actor,
        claimed,
        &result,
        &protocol_encrypted,
        &receipt_sha256,
    )
    .await
}

fn validate_and_encrypt_protocol(raw: &str) -> Result<String, (&'static str, laravel::Error)> {
    let protocol_trimmed = validate_protocol_number(raw).map_err(|err| ("missing_protocol_number", err))?;
    crypt::encrypt_string(protocol_trimmed).map_err(|err| ("protocol_encrypt_failed", err))
}

async fn is_claim_still_active(firm_id: i64, package_id: i64, claimed_revision: i64) -> laravel::Result<bool> {
    let active = FilingPackage::query()
        .filter(
            FilingPackage::firm_id.eq(firm_id)
                & FilingPackage::id.eq(package_id)
                & FilingPackage::status.eq(STATUS_SUBMITTING)
                & FilingPackage::revision.eq(claimed_revision),
        )
        .exists()
        .await?;
    Ok(active)
}

async fn persist_and_finalize(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: &ClaimedSubmission,
    result: &FilingSubmissionResult,
    protocol_encrypted: &str,
    receipt_sha256: &str,
) -> laravel::Result<SubmitOutcome> {
    let stored = Box::pin(store_receipt_files(
        package.firm_id,
        package.deadline_id,
        legal_case,
        actor,
        result,
    ))
    .await;
    let (filing_proof_id, receipt_vault_document_id) = match stored {
        Ok(ids) => ids,
        Err(err) => {
            let code = "receipt_storage_failed_after_submit";
            return handle_post_submit_failure(package, actor, claimed, code, err, Some(protocol_encrypted)).await;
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
    finalize_filed_outcome(package, legal_case, actor, claimed, record).await
}

async fn handle_post_submit_failure(
    package: &FilingPackage,
    actor: &User,
    claimed: &ClaimedSubmission,
    handoff_code: &'static str,
    manual_err: laravel::Error,
    protocol_encrypted: Option<&str>,
) -> laravel::Result<SubmitOutcome> {
    if claimed.channel == "manual" {
        let _ = revert_submitting_status(
            package.firm_id,
            package.id,
            claimed.claimed_revision,
            &claimed.previous_status,
        )
        .await;
        return Err(manual_err);
    }
    handle_filer_error(
        package,
        actor,
        error_ctx(claimed, protocol_encrypted),
        CourtFilerError::handoff(handoff_code),
    )
    .await
}

async fn finalize_filed_outcome(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: &ClaimedSubmission,
    record: FiledRecord<'_>,
) -> laravel::Result<SubmitOutcome> {
    let finalized = db::transaction(async |tx| {
        finalize_filed_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            claimed.claimed_revision,
            &record,
        )
        .await
    })
    .await;
    let attempt_id = match finalized {
        Ok(id) => id,
        Err(err) => return recover_finalize_failure(package, actor, claimed, &record, err).await,
    };
    advance_linked_deadline_after_filed(
        package.firm_id,
        package.deadline_id,
        legal_case,
        actor,
        record.filing_proof_id,
        record.filed_at,
    )
    .await?;
    log_filed_event(package, actor.id, attempt_id, &record).await?;
    Ok(SubmitOutcome::Filed {
        package: FilingPackage::find_or_fail(package.id).await?,
        attempt: FilingAttempt::find_or_fail(attempt_id).await?,
        filing_proof_id: record.filing_proof_id,
        receipt_vault_document_id: record.receipt_vault_document_id,
    })
}

async fn recover_finalize_failure(
    package: &FilingPackage,
    actor: &User,
    claimed: &ClaimedSubmission,
    record: &FiledRecord<'_>,
    err: laravel::Error,
) -> laravel::Result<SubmitOutcome> {
    if let Some(late) = record_late_reply_on_handoff(
        package,
        actor,
        claimed.channel,
        record.protocol_encrypted,
        record.receipt_sha256,
    )
    .await?
    {
        return Ok(late);
    }
    let code = "finalize_filed_failed_after_submit";
    handle_post_submit_failure(package, actor, claimed, code, err, Some(record.protocol_encrypted)).await
}

async fn log_filed_event(
    package: &FilingPackage,
    actor_id: i64,
    attempt_id: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<()> {
    log_package_event(
        package.firm_id,
        actor_id,
        "filing_package.filed",
        package.id,
        json!({
            "attempt_id": attempt_id,
            "channel": record.channel,
            "filing_proof_id": record.filing_proof_id,
            "receipt_vault_document_id": record.receipt_vault_document_id,
        }),
    )
    .await
}
