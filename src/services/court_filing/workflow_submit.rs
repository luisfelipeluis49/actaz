//! Filing execution & protocol receipt persistence for `CourtFiler` (#212, ADR 0015 & ADR 0079).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::ToSpan;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::deadline_workflow::{self, WorkflowStatus, invalid};
use crate::models::filing_package::{
    ATTEMPT_STATUS_FAILED, ATTEMPT_STATUS_HANDOFF_REQUIRED, ATTEMPT_STATUS_SUBMITTED, STATUS_CONFIRMED, STATUS_FILED,
    STATUS_HANDOFF_REQUIRED,
};
use crate::models::filing_proof::NewFilingProof;
use crate::models::{Deadline, FilingAttempt, FilingPackage, FilingProof, LegalCase, User};
use crate::services::court_filing::checklist::compute_manifest_sha256;
use crate::services::court_filing::workflow_helpers::{
    check_revision, load_preflight_attachments, lock_package, log_package_event, reject_terminal,
};
use crate::services::court_filing::{
    CourtFiler, CourtFilerError, FilingAttachmentSpec, FilingRequest, FilingSubmissionResult, ManualReceiptInput,
};
use crate::services::vault::{self, NewDocument};
use crate::support::cnj::CnjNumber;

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

struct FiledRecord<'a> {
    channel: &'static str,
    protocol_encrypted: &'a str,
    receipt_sha256: &'a str,
    filed_at: laravel::time::Timestamp,
    filing_proof_id: Option<i64>,
    receipt_vault_document_id: Option<i64>,
}

pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    let request = prepare_filing_request(package, actor, expected_revision, manual_receipt).await?;

    match filer.submit(&request).await {
        Ok(result) => {
            Box::pin(complete_filed_submission(
                package,
                legal_case,
                actor,
                expected_revision,
                filer.channel(),
                result,
            ))
            .await
        }
        Err(err) => handle_filer_error(package, actor, expected_revision, filer.channel(), err).await,
    }
}

async fn prepare_filing_request(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<FilingRequest> {
    db::transaction(async |tx| {
        prepare_filing_request_tx(
            tx,
            package.firm_id,
            package.id,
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
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<FilingRequest> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, expected_revision)?;
    let (confirmed_by, confirmation_sha) = verify_confirmation(&locked, actor)?;
    let attachments = load_preflight_attachments(tx, locked.firm_id, locked.id).await?;
    if compute_manifest_sha256(&locked.court_code, &locked.petition_kind, &attachments) != confirmation_sha {
        return Err(invalid(
            "confirmation",
            "O pacote foi alterado após a confirmação. Execute nova conferência e confirme novamente.",
        ));
    }
    build_filing_request(locked, confirmed_by, confirmation_sha, attachments, manual_receipt)
}

fn build_filing_request(
    locked: FilingPackage,
    confirmed_by_user_id: i64,
    confirmation_sha256: String,
    attachments: Vec<crate::services::court_filing::checklist::PreflightAttachmentInput>,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<FilingRequest> {
    let meta = locked.resolved_metadata()?;
    let cnj_digits = CnjNumber::parse(&meta.cnj_number)
        .map(|c| c.raw_digits())
        .map_err(|_| invalid("cnj_number", "Número CNJ inválido para protocolo."))?;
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
    Ok(FilingRequest {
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
    })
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
    expected_revision: i64,
    channel: &'static str,
    result: FilingSubmissionResult,
) -> laravel::Result<SubmitOutcome> {
    if result.filed_at > laravel::now().timestamp() + 1.minute() {
        return Err(invalid(
            "filed_at",
            "A data e hora do protocolo não podem estar no futuro.",
        ));
    }
    let receipt_sha256 = hex::encode(Sha256::digest(&result.receipt_bytes));
    let protocol_encrypted = crypt::encrypt_string(result.protocol_number.trim())?;
    let (filing_proof_id, receipt_vault_document_id) =
        Box::pin(store_receipt(package, legal_case, actor, &result)).await?;
    let record = FiledRecord {
        channel,
        protocol_encrypted: &protocol_encrypted,
        receipt_sha256: &receipt_sha256,
        filed_at: result.filed_at,
        filing_proof_id,
        receipt_vault_document_id,
    };
    let attempt_id = db::transaction(async |tx| {
        finalize_filed_tx(tx, package.firm_id, package.id, actor.id, expected_revision, &record).await
    })
    .await?;
    log_filed_event(package, actor.id, attempt_id, &record).await?;
    Ok(SubmitOutcome::Filed {
        package: FilingPackage::find_or_fail(package.id).await?,
        attempt: FilingAttempt::find_or_fail(attempt_id).await?,
        filing_proof_id,
        receipt_vault_document_id,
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

async fn finalize_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, expected_revision)?;
    let att_id = insert_attempt(
        tx,
        locked.firm_id,
        locked.id,
        record.channel,
        actor_id,
        ATTEMPT_STATUS_SUBMITTED,
        None,
        Some(record.receipt_sha256),
    )
    .await?;
    update_package_filed(tx, locked.firm_id, locked.id, actor_id, record).await?;
    Ok(att_id)
}

async fn update_package_filed(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, filed_by_user_id = $2, filed_at = $3,
             protocol_number_encrypted = $4, filing_proof_id = $5,
             receipt_vault_document_id = $6, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $7 AND id = $8",
    )
    .bind(STATUS_FILED)
    .bind(actor_id)
    .bind(record.filed_at)
    .bind(record.protocol_encrypted)
    .bind(record.filing_proof_id)
    .bind(record.receipt_vault_document_id)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(())
}

async fn store_receipt(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    if let Some(deadline_id) = package.deadline_id {
        let deadline = Deadline::query()
            .filter(
                Deadline::id.eq(deadline_id)
                    & Deadline::firm_id.eq(package.firm_id)
                    & Deadline::legal_case_id.eq(legal_case.id),
            )
            .first()
            .await?;
        if let Some(deadline) = deadline {
            return Box::pin(store_deadline_receipt(deadline, legal_case, actor, result)).await;
        }
    }

    let doc = Box::pin(vault::store_bytes(
        legal_case.firm_id,
        NewDocument {
            title: "Comprovante de protocolo",
            kind: "receipt",
            legal_case_id: Some(legal_case.id),
            contact_id: legal_case.contact_id,
            uploaded_by_id: Some(actor.id),
            retention_obligation: true,
            source_filing_proof_id: None,
            record_upload: true,
        },
        result.receipt_bytes.clone(),
    ))
    .await?;
    Ok((None, Some(doc.id)))
}

async fn store_deadline_receipt(
    deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let new_proof = NewFilingProof {
        bytes: result.receipt_bytes.clone(),
        protocol_number: result.protocol_number.clone(),
        filed_at: result.filed_at,
    };
    let proof = if deadline.cancelled_at.is_none() && deadline.workflow() == WorkflowStatus::InProgress {
        Box::pin(deadline_workflow::file(deadline, legal_case, actor, new_proof))
            .await?
            .proof
    } else {
        Box::pin(FilingProof::store(&deadline, legal_case, actor, new_proof)).await?
    };
    let vault_doc = vault::by_filing_proof(legal_case.firm_id, proof.id).await?;
    Ok((Some(proof.id), vault_doc.map(|d| d.id)))
}

async fn handle_filer_error(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    channel: &'static str,
    err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    if let Some(validation_err) = map_manual_validation_error(&err) {
        return Err(validation_err);
    }
    let attempt_id = db::transaction(async |tx| {
        record_error_attempt_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            expected_revision,
            channel,
            &err,
        )
        .await
    })
    .await?;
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
    expected_revision: i64,
    channel: &'static str,
    err: &CourtFilerError,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, expected_revision)?;
    let status = if err.handoff_required {
        ATTEMPT_STATUS_HANDOFF_REQUIRED
    } else {
        ATTEMPT_STATUS_FAILED
    };
    let att_id = insert_attempt(
        tx,
        locked.firm_id,
        locked.id,
        channel,
        actor_id,
        status,
        Some(err.code),
        None,
    )
    .await?;
    if err.handoff_required {
        tx.query("UPDATE filing_packages SET status = $1, revision = revision + 1, updated_at = NOW() WHERE firm_id = $2 AND id = $3")
            .bind(STATUS_HANDOFF_REQUIRED)
            .bind(locked.firm_id)
            .bind(locked.id)
            .update()
            .await?;
    }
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

#[allow(clippy::too_many_arguments)]
async fn insert_attempt(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    channel: &str,
    actor_user_id: i64,
    status: &str,
    error_code: Option<&str>,
    receipt_sha256: Option<&str>,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO filing_attempts (
            firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256, created_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,NOW())
        RETURNING id",
    )
    .bind(firm_id)
    .bind(package_id)
    .bind(channel)
    .bind(actor_user_id)
    .bind(status)
    .bind(error_code)
    .bind(receipt_sha256)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}
