//! Filing execution & atomic submission claim for `CourtFiler` (#212, ADR 0015 & ADR 0079).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_FAILED, ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_CONFIRMED, STATUS_HANDOFF_REQUIRED,
    STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User};
use crate::services::court_filing::checklist::{PreflightAttachmentInput, compute_manifest_sha256};
use crate::services::court_filing::workflow_helpers::{
    check_revision, load_attachment_rows, lock_package, log_package_event, parse_package_cnj_digits, reject_submitting,
    reject_terminal,
};
use crate::services::court_filing::workflow_receipt::{FiledRecord, finalize_filed_tx, insert_attempt, store_receipt};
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
    let (request, claimed_revision) =
        prepare_filing_request(package, legal_case.is_sealed, actor, expected_revision, manual_receipt).await?;

    match filer.submit(&request).await {
        Ok(result) => {
            Box::pin(complete_filed_submission(
                package,
                legal_case,
                actor,
                claimed_revision,
                filer.channel(),
                result,
            ))
            .await
        }
        Err(err) => handle_filer_error(package, actor, claimed_revision, filer.channel(), err).await,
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

async fn prepare_filing_request(
    package: &FilingPackage,
    case_is_sealed: bool,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<(FilingRequest, i64)> {
    db::transaction(async |tx| {
        prepare_filing_request_tx(
            tx,
            package.firm_id,
            package.id,
            case_is_sealed,
            actor,
            expected_revision,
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
    case_is_sealed: bool,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<(FilingRequest, i64)> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    let (confirmed_by, confirmation_sha) = verify_confirmation(&locked, actor)?;
    let cnj_digits = parse_package_cnj_digits(&locked)?;
    let rows = load_attachment_rows(tx, locked.firm_id, locked.id).await?;
    let preflight = to_preflight_inputs(&rows);
    if compute_manifest_sha256(&cnj_digits, &locked.court_code, &locked.petition_kind, &preflight) != confirmation_sha {
        return Err(invalid(
            "confirmation",
            "O pacote foi alterado após a confirmação. Execute nova conferência e confirme novamente.",
        ));
    }
    let claimed_revision = claim_submitting_tx(tx, locked.firm_id, locked.id, locked.revision).await?;
    let request = build_filing_request(
        locked,
        case_is_sealed,
        cnj_digits,
        confirmed_by,
        confirmation_sha,
        rows,
        manual_receipt,
    );
    Ok((request, claimed_revision))
}

fn to_preflight_inputs(rows: &[crate::models::FilingPackageAttachment]) -> Vec<PreflightAttachmentInput> {
    rows.iter()
        .map(|row| PreflightAttachmentInput {
            position: row.position,
            role: row.role.clone(),
            mime_type: row.mime_type.clone(),
            size_bytes: row.size_bytes,
            document_sha256: row.document_sha256.clone(),
        })
        .collect()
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
    case_is_sealed: bool,
    cnj_digits: String,
    confirmed_by_user_id: i64,
    confirmation_sha256: String,
    attachments: Vec<crate::models::FilingPackageAttachment>,
    manual_receipt: Option<ManualReceiptInput>,
) -> FilingRequest {
    let specs = attachments
        .into_iter()
        .map(|a| {
            let label = a.resolved_label();
            let is_sealed = a.sealed_label_encrypted.is_some();
            FilingAttachmentSpec {
                vault_document_id: a.vault_document_id,
                position: a.position,
                role: a.role,
                label,
                is_sealed,
                document_sha256: a.document_sha256,
                size_bytes: a.size_bytes,
                mime_type: a.mime_type,
            }
        })
        .collect();
    FilingRequest {
        firm_id: locked.firm_id,
        package_id: locked.id,
        case_is_sealed,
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

fn verify_confirmation(package: &FilingPackage, actor: &User) -> laravel::Result<(i64, String)> {
    let (Some(confirmed_by), Some(sha)) = (package.confirmed_by_user_id, package.confirmation_sha256.clone()) else {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    };
    if package.status != STATUS_CONFIRMED {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    }
    if package.double_check_required {
        let Some(reviewer_id) = package.double_checked_by_user_id else {
            return Err(invalid(
                "double_check",
                "Este pacote exige dupla checagem por outro advogado antes do protocolo.",
            ));
        };
        if reviewer_id == confirmed_by || reviewer_id == actor.id {
            return Err(laravel::abort_with(
                403,
                "Segregação de funções: a dupla checagem deve ser feita por outra pessoa.",
            ));
        }
    }
    Ok((confirmed_by, sha))
}

async fn complete_filed_submission(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed_revision: i64,
    channel: &'static str,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    if let Err(err) = validate_filed_at(result.filed_at) {
        let code = "invalid_court_timestamp";
        return handle_post_submit_failure(package, actor, claimed_revision, channel, code, err).await;
    }
    let receipt_sha256 = hex::encode(Sha256::digest(&result.receipt_bytes));
    let protocol_encrypted = crypt::encrypt_string(result.protocol_number.trim())?;
    let stored = store_receipt_or_revert(package, legal_case, actor, claimed_revision, channel, &result).await;
    let (filing_proof_id, receipt_vault_document_id) = match stored {
        Ok(ids) => ids,
        Err(err) => {
            let code = "receipt_storage_failed_after_submit";
            return handle_post_submit_failure(package, actor, claimed_revision, channel, code, err).await;
        }
    };
    let record = FiledRecord {
        channel,
        protocol_encrypted: &protocol_encrypted,
        receipt_sha256: &receipt_sha256,
        filed_at: result.filed_at,
        filing_proof_id,
        receipt_vault_document_id,
    };
    finalize_filed_outcome(package, actor.id, claimed_revision, record).await
}

async fn handle_post_submit_failure(
    package: &FilingPackage,
    actor: &User,
    claimed_revision: i64,
    channel: &'static str,
    handoff_code: &'static str,
    manual_err: laravel::Error,
) -> laravel::Result<SubmitOutcome> {
    if channel == "manual" {
        let _ = revert_submitting_to_confirmed(package.firm_id, package.id, claimed_revision).await;
        return Err(manual_err);
    }
    handle_filer_error(
        package,
        actor,
        claimed_revision,
        channel,
        CourtFilerError::handoff(handoff_code),
    )
    .await
}

async fn finalize_filed_outcome(
    package: &FilingPackage,
    actor_id: i64,
    claimed_revision: i64,
    record: FiledRecord<'_>,
) -> laravel::Result<SubmitOutcome> {
    let attempt_id = db::transaction(async |tx| {
        finalize_filed_tx(tx, package.firm_id, package.id, actor_id, claimed_revision, &record).await
    })
    .await?;
    log_filed_event(package, actor_id, attempt_id, &record).await?;
    Ok(SubmitOutcome::Filed {
        package: FilingPackage::find_or_fail(package.id).await?,
        attempt: FilingAttempt::find_or_fail(attempt_id).await?,
        filing_proof_id: record.filing_proof_id,
        receipt_vault_document_id: record.receipt_vault_document_id,
    })
}

async fn store_receipt_or_revert(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    claimed_revision: i64,
    channel: &'static str,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    match Box::pin(store_receipt(
        package.firm_id,
        package.deadline_id,
        legal_case,
        actor,
        result,
    ))
    .await
    {
        Ok(ids) => Ok(ids),
        Err(err) => {
            if channel == "manual" {
                let _ = revert_submitting_to_confirmed(package.firm_id, package.id, claimed_revision).await;
            }
            Err(err)
        }
    }
}

async fn revert_submitting_to_confirmed(firm_id: i64, package_id: i64, claimed_revision: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(
            "UPDATE filing_packages
             SET status = $1, revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $2 AND id = $3 AND status = $4 AND revision = $5",
        )
        .bind(STATUS_CONFIRMED)
        .bind(firm_id)
        .bind(package_id)
        .bind(STATUS_SUBMITTING)
        .bind(claimed_revision)
        .update()
        .await?;
        Ok(())
    })
    .await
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
    claimed_revision: i64,
    channel: &'static str,
    err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    let attempt_id = db::transaction(async |tx| {
        record_error_attempt_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            claimed_revision,
            channel,
            &err,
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
        json!({ "attempt_id": attempt_id, "channel": channel, "error_code": err.code }),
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

async fn record_error_attempt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    channel: &'static str,
    err: &CourtFilerError,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, claimed_revision)?;
    let (attempt_status, next_package_status) = if err.handoff_required {
        (ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_HANDOFF_REQUIRED)
    } else {
        (ATTEMPT_STATUS_FAILED, STATUS_CONFIRMED)
    };
    let att_id = insert_attempt(
        tx,
        locked.firm_id,
        locked.id,
        channel,
        actor_id,
        attempt_status,
        Some(err.code),
        None,
    )
    .await?;
    tx.query(
        "UPDATE filing_packages
         SET status = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(next_package_status)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(att_id)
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
