//! Filing execution, disconnect-safe spawned send, immediate protocol persistence,
//! and atomic finalization (#212, #436, #457, ADR 0079).

use std::time::Duration;

use laravel::db;
use sha2::{Digest, Sha256};

use crate::models::{FilingPackage, LEVEL_SIGILOSO, LegalCase, User};
use crate::services::court_filing::departure::{Departure, send_within_limits};
use crate::services::court_filing::workflow_claim::ClaimedSubmission;
use crate::services::court_filing::workflow_entry::SubmitLimits;
use crate::services::court_filing::workflow_errors::{ErrorAttemptCtx, handle_filer_error, revert_submitting_status};
use crate::services::court_filing::workflow_outcome::SubmitOutcome;
use crate::services::court_filing::workflow_protocol::{
    ConfirmedNumber, INVALID_PROTOCOL_CODE, ProtocolSaveState, number_to_record, persist_claimed_protocol,
    validate_and_encrypt_protocol, validate_filed_at,
};
use crate::services::court_filing::workflow_receipt::{
    DeadlineFilingPlan, FiledRecord, FinalizedFiling, finalize_filed_tx, prepare_deadline_precheck,
};
use crate::services::court_filing::workflow_recovery::{LateReplyInput, record_late_reply};
use crate::services::court_filing::workflow_storage::ReceiptStorage;
use crate::services::court_filing::workflow_unsaved::{UnsavedAnswer, return_unsaved_answer};
use crate::services::court_filing::{CourtFiler, CourtFilerError, FilingSubmissionResult};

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

/// Every way out of an automated attempt is an outcome. An error here means that the database refused the answer,
/// and an error page would hide it, so the answer itself goes back to the lawyer and to the storage disk.
pub(super) async fn run_claimed_submission(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: ClaimedSubmission,
    filer: &dyn CourtFiler,
    limits: SubmitLimits,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    let ctx = SubmissionCtx {
        package,
        legal_case,
        actor,
        storage_timeout: limits.storage,
        storage,
    };
    let departure = Departure::for_claim(package.firm_id, package.id, claimed.claimed_revision);
    let mut answer = send_within_limits(filer, &claimed.request, &departure, limits.preparation, limits.answer).await;
    if let Err(err) = &mut answer
        && (legal_case.is_sealed || legal_case.confidentiality_level == LEVEL_SIGILOSO)
    {
        err.court_message = None;
    }
    let channel = claimed.channel;
    let unsaved = UnsavedAnswer::from_answer(&answer);
    let recorded = match answer {
        Ok(result) => Box::pin(complete_filed_submission(&ctx, claimed, result)).await,
        Err(err) => handle_filer_error_preserving_protocol(package, actor, &claimed, err).await,
    };
    match recorded {
        Err(_) if channel != "manual" => {
            Ok(return_unsaved_answer(package, actor, channel, unsaved, limits.storage).await)
        }
        done => done,
    }
}

async fn handle_filer_error_preserving_protocol(
    package: &FilingPackage,
    actor: &User,
    claimed: &ClaimedSubmission,
    err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    let raw_proto = err.protocol_number.clone();
    let secondary = err.secondary_protocol.clone();
    let unconfirmed = err.protocol_unconfirmed;
    let checked = raw_proto.as_deref().map(validate_and_encrypt_protocol);
    if let Some((plain, enc)) = checked.map_or(Ok(None), number_to_record)? {
        let ctx = error_ctx(claimed, Some(plain), Some(&enc), unconfirmed, secondary.as_deref());
        let ctx = ErrorAttemptCtx {
            court_filed_at: err.filed_at,
            ..ctx
        };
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
        recovery_key: None,
        court_filed_at: None,
    }
}

async fn complete_filed_submission(
    ctx: &SubmissionCtx<'_>,
    mut claimed: ClaimedSubmission,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    let (protocol_plain, protocol_encrypted) = match validate_and_encrypt_protocol(&result.protocol_number) {
        Ok(pair) => pair,
        // The caller gives the number back to the lawyer instead of recording an answer without it.
        Err((code, err)) if code != INVALID_PROTOCOL_CODE => {
            revert_manual_claim(ctx, &claimed).await;
            return Err(err);
        }
        Err((code, err)) => return handle_post_submit_failure(ctx, &claimed, code, err, None).await,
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
        return handle_post_submit_failure(ctx, &claimed, "invalid_court_timestamp", err, Some(&reply)).await;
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
        ConfirmedNumber {
            plain: reply.protocol_plain,
            encrypted: &reply.protocol_encrypted,
            court_filed_at: reply.result.filed_at,
        },
    )
    .await;
    match res {
        Ok(ProtocolSaveState::Saved(new_rev)) => {
            claimed.claimed_revision = new_rev;
            Ok(None)
        }
        // The second write is also the last attempt to save the number when the first one failed.
        Ok(ProtocolSaveState::ClaimLost) | Err(_) => record_late_from_reply(ctx, claimed, reply).await.map(Some),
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
        recovery_key: None,
        court_filed_at: Some(reply.result.filed_at),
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
        Err(err) => {
            return handle_post_submit_failure(ctx, claimed, "finalize_filed_failed_after_submit", err, Some(reply))
                .await;
        }
    };
    let (proof_id, vault_doc_id) = match store_filing_receipt_for(ctx, reply.result).await {
        Ok(ids) => ids,
        Err(err) => {
            return handle_post_submit_failure(ctx, claimed, "receipt_storage_failed_after_submit", err, Some(reply))
                .await;
        }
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

async fn handle_post_submit_failure(
    ctx: &SubmissionCtx<'_>,
    claimed: &ClaimedSubmission,
    handoff_code: &'static str,
    manual_err: laravel::Error,
    reply: Option<&VerifiedReply<'_>>,
) -> laravel::Result<SubmitOutcome> {
    if claimed.channel == "manual" {
        revert_manual_claim(ctx, claimed).await;
        return Err(manual_err);
    }
    let attempt = ErrorAttemptCtx {
        court_filed_at: reply.map(|r| r.result.filed_at),
        ..error_ctx(
            claimed,
            reply.map(|r| r.protocol_plain),
            reply.map(|r| r.protocol_encrypted.as_str()),
            false,
            None,
        )
    };
    handle_filer_error(ctx.package, ctx.actor, attempt, CourtFilerError::handoff(handoff_code)).await
}

/// A person is typing the receipt, so nothing was sent and the package goes back to where it was.
async fn revert_manual_claim(ctx: &SubmissionCtx<'_>, claimed: &ClaimedSubmission) {
    if claimed.channel == "manual" {
        let _ = revert_submitting_status(
            ctx.package.firm_id,
            ctx.package.id,
            claimed.claimed_revision,
            &claimed.previous_status,
        )
        .await;
    }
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
        return handle_post_submit_failure(ctx, claimed, "finalize_filed_failed_after_submit", err, None).await;
    }
    let input = LateReplyInput {
        channel: claimed.channel,
        protocol_plain: record.protocol_plain,
        protocol_encrypted: record.protocol_encrypted,
        receipt_sha256: record.receipt_sha256,
        result: None,
        storage_timeout: ctx.storage_timeout,
        recovery_key: None,
        court_filed_at: Some(record.filed_at),
    };
    record_late_reply(ctx.package, ctx.legal_case, ctx.actor, input, ctx.storage).await
}
