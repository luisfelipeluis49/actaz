//! Filing execution & atomic submission claim for `CourtFiler` (#212, ADR 0015 & ADR 0079).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{STATUS_CONFIRMED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING};
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User};
use crate::services::court_filing::checklist::{PreflightAttachmentInput, compute_manifest_sha256};
use crate::services::court_filing::workflow_helpers::{
    check_revision, load_preflight_attachments, lock_package, log_package_event, parse_package_cnj_digits,
    reject_submitting, reject_terminal,
};
use crate::services::court_filing::workflow_receipt::{FiledRecord, finalize_filed_tx, store_receipt};
use crate::services::court_filing::workflow_recovery::{record_error_attempt_tx, revert_submitting_status};
use crate::services::court_filing::{
    CourtFiler, CourtFilerError, FilingAttachmentSpec, FilingRequest, FilingSubmissionResult, ManualReceiptInput,
};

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

struct ClaimedSubmission {
    request: FilingRequest,
    claimed_revision: i64,
    previous_status: String,
    channel: &'static str,
}

pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    if let Some(ref receipt) = manual_receipt {
        validate_filed_at(receipt.filed_at)?;
    }
    let claimed = prepare_filing_request(package, actor, expected_revision, filer.channel(), manual_receipt).await?;

    match filer.submit(&claimed.request).await {
        Ok(result) => Box::pin(complete_filed_submission(package, legal_case, actor, &claimed, result)).await,
        Err(err) => handle_filer_error(package, actor, &claimed, err, None).await,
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

async fn prepare_filing_request(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    channel: &'static str,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<ClaimedSubmission> {
    db::transaction(async |tx| {
        prepare_filing_request_tx(
            tx,
            package.firm_id,
            package.id,
            actor,
            expected_revision,
            channel,
            manual_receipt,
        )
        .await
    })
    .await
}

async fn prepare_filing_request_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor: &User,
    expected_revision: i64,
    channel: &'static str,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<ClaimedSubmission> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    let (confirmed_by, confirmation_sha) = verify_confirmation(&locked, actor, channel == "manual")?;
    let cnj_digits = parse_package_cnj_digits(&locked)?;
    let attachments = load_preflight_attachments(tx, locked.firm_id, locked.id).await?;
    if compute_manifest_sha256(&cnj_digits, &locked.court_code, &locked.petition_kind, &attachments) != confirmation_sha
    {
        return Err(invalid(
            "confirmation",
            "O pacote foi alterado após a confirmação. Execute nova conferência e confirme novamente.",
        ));
    }
    let previous_status = locked.status.clone();
    let claimed_revision = claim_submitting_tx(tx, locked.firm_id, locked.id, locked.revision).await?;
    let request = build_filing_request(
        locked,
        cnj_digits,
        confirmed_by,
        confirmation_sha,
        attachments,
        manual_receipt,
    );
    Ok(ClaimedSubmission {
        request,
        claimed_revision,
        previous_status,
        channel,
    })
}

async fn claim_submitting_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    current_revision: i64,
) -> laravel::Result<i64> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(STATUS_SUBMITTING)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(current_revision + 1)
}

fn build_filing_request(
    locked: FilingPackage,
    cnj_digits: String,
    confirmed_by_user_id: i64,
    confirmation_sha256: String,
    attachments: Vec<PreflightAttachmentInput>,
    manual_receipt: Option<ManualReceiptInput>,
) -> FilingRequest {
    let specs = attachments
        .into_iter()
        .map(|a| FilingAttachmentSpec {
            position: a.position,
            role: a.role,
            document_sha256: a.document_sha256,
            size_bytes: a.size_bytes,
            mime_type: a.mime_type,
        })
        .collect();
    FilingRequest {
        firm_id: locked.firm_id,
        package_id: locked.id,
        cnj_digits,
        court_code: locked.court_code,
        court_system: locked.court_system,
        petition_kind: locked.petition_kind,
        confirmation_sha256,
        confirmed_by_user_id,
        attachments: specs,
        manual_receipt,
    }
}

fn verify_confirmation(package: &FilingPackage, actor: &User, is_manual: bool) -> laravel::Result<(i64, String)> {
    let (Some(confirmed_by), Some(sha)) = (package.confirmed_by_user_id, package.confirmation_sha256.clone()) else {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    };
    if !is_manual && package.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Houve tentativa anterior sem confirmação conclusiva. Registre que você conferiu no tribunal e não encontrou o protocolo antes de enviar automaticamente de novo.",
        ));
    }
    let valid_status = if is_manual {
        matches!(package.status.as_str(), STATUS_CONFIRMED | STATUS_HANDOFF_REQUIRED)
    } else {
        package.status == STATUS_CONFIRMED
    };
    if !valid_status {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    }
    verify_double_check(package, confirmed_by, actor.id)?;
    Ok((confirmed_by, sha))
}

fn verify_double_check(package: &FilingPackage, confirmed_by: i64, actor_id: i64) -> laravel::Result<()> {
    if !package.double_check_required {
        return Ok(());
    }
    let Some(reviewer_id) = package.double_checked_by_user_id else {
        return Err(invalid(
            "double_check",
            "Este pacote exige dupla checagem por outro advogado antes do protocolo.",
        ));
    };
    if reviewer_id == confirmed_by || reviewer_id == actor_id {
        return Err(laravel::abort_with(
            403,
            "Segregação de funções: a dupla checagem deve ser feita por outra pessoa.",
        ));
    }
    Ok(())
}

async fn complete_filed_submission(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed: &ClaimedSubmission,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    let protocol_encrypted = match prepare_verified_protocol(&result) {
        Ok(enc) => enc,
        Err((code, err)) => return handle_post_submit_failure(package, actor, claimed, code, err, None).await,
    };
    let receipt_sha256 = hex::encode(Sha256::digest(&result.receipt_bytes));
    let (filing_proof_id, receipt_vault_document_id) = match Box::pin(store_receipt(
        package.firm_id,
        package.deadline_id,
        legal_case,
        actor,
        &result,
    ))
    .await
    {
        Ok(ids) => ids,
        Err(err) => {
            let code = "receipt_storage_failed_after_submit";
            return handle_post_submit_failure(package, actor, claimed, code, err, Some(&protocol_encrypted)).await;
        }
    };
    let record = FiledRecord {
        channel: claimed.channel,
        protocol_encrypted: &protocol_encrypted,
        receipt_sha256: &receipt_sha256,
        filed_at: result.filed_at,
        filing_proof_id,
        receipt_vault_document_id,
    };
    finalize_filed_outcome(package, actor, claimed, record).await
}

fn prepare_verified_protocol(result: &FilingSubmissionResult) -> Result<String, (&'static str, laravel::Error)> {
    let protocol_trimmed =
        validate_protocol_number(&result.protocol_number).map_err(|err| ("missing_protocol_number", err))?;
    validate_filed_at(result.filed_at).map_err(|err| ("invalid_court_timestamp", err))?;
    crypt::encrypt_string(protocol_trimmed).map_err(|err| ("protocol_encrypt_failed", err))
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
        claimed,
        CourtFilerError::handoff(handoff_code),
        protocol_encrypted,
    )
    .await
}

async fn finalize_filed_outcome(
    package: &FilingPackage,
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
        Err(err) => {
            return handle_post_submit_failure(
                package,
                actor,
                claimed,
                "finalize_filed_failed_after_submit",
                err,
                Some(record.protocol_encrypted),
            )
            .await;
        }
    };
    log_filed_event(package, actor.id, attempt_id, &record).await?;
    Ok(SubmitOutcome::Filed {
        package: FilingPackage::find_or_fail(package.id).await?,
        attempt: FilingAttempt::find_or_fail(attempt_id).await?,
        filing_proof_id: record.filing_proof_id,
        receipt_vault_document_id: record.receipt_vault_document_id,
    })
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

async fn handle_filer_error(
    package: &FilingPackage,
    actor: &User,
    claimed: &ClaimedSubmission,
    err: CourtFilerError,
    protocol_encrypted: Option<&str>,
) -> laravel::Result<SubmitOutcome> {
    let attempt_id = db::transaction(async |tx| {
        record_error_attempt_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            claimed.claimed_revision,
            &claimed.previous_status,
            claimed.channel,
            &err,
            protocol_encrypted,
        )
        .await
    })
    .await?;
    if let Some(validation_err) = map_manual_validation_error(&err) {
        return Err(validation_err);
    }
    let action = if err.handoff_required {
        "filing_package.handoff_required"
    } else {
        "filing_package.failed"
    };
    log_package_event(
        package.firm_id,
        actor.id,
        action,
        package.id,
        json!({ "attempt_id": attempt_id, "channel": claimed.channel, "error_code": err.code }),
    )
    .await?;
    build_error_outcome(package.id, attempt_id, &err).await
}

async fn build_error_outcome(
    package_id: i64,
    attempt_id: i64,
    err: &CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    let package = FilingPackage::find_or_fail(package_id).await?;
    let attempt = FilingAttempt::find_or_fail(attempt_id).await?;
    let error_code = err.code.to_string();
    if err.handoff_required {
        return Ok(SubmitOutcome::HandoffRequired {
            package,
            attempt,
            error_code,
        });
    }
    Ok(SubmitOutcome::Failed {
        package,
        attempt,
        error_code,
    })
}

fn map_manual_validation_error(err: &CourtFilerError) -> Option<laravel::Error> {
    match err.code {
        "missing_receipt" => Some(invalid("receipt", "Anexe o comprovante de protocolo.")),
        "invalid_protocol_number" => Some(invalid(
            "protocol_number",
            "Informe um número de protocolo válido (até 120 caracteres).",
        )),
        "invalid_receipt_size" => Some(invalid("receipt", "O comprovante deve ter até 5 MB.")),
        "invalid_receipt_mime" => Some(invalid("receipt", "Envie um comprovante em PDF, JPG ou PNG.")),
        _ => None,
    }
}
