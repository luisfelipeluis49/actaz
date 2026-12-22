//! Protocol receipt persistence and attempt recording helpers for `workflow_submit` (#212, ADR 0015 & ADR 0079).

use laravel::db::Transaction;
use laravel::time::Timestamp;

use crate::models::deadline_workflow::{self, WorkflowStatus};
use crate::models::filing_package::{ATTEMPT_STATUS_SUBMITTED, STATUS_FILED, STATUS_SUBMITTING};
use crate::models::filing_proof::NewFilingProof;
use crate::models::{Deadline, FilingProof, LegalCase, User};
use crate::services::court_filing::FilingSubmissionResult;
use crate::services::court_filing::workflow_helpers::{check_revision, lock_package, reject_terminal};
use crate::services::vault::{self, NewDocument};

pub(super) struct FiledRecord<'a> {
    pub channel: &'static str,
    pub protocol_encrypted: &'a str,
    pub receipt_sha256: &'a str,
    pub filed_at: Timestamp,
    pub filing_proof_id: Option<i64>,
    pub receipt_vault_document_id: Option<i64>,
}

const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
const SCREENSHOT_MIMES: [&str; 2] = ["image/png", "image/jpeg"];

/// Stores the protocol receipt (as a `FilingProof` or standalone Vault document) and evidence
/// screenshots WITHOUT mutating the linked deadline's workflow status. The deadline advances
/// only after `finalize_filed_tx` commits the `FilingPackage` as `filed` (#436).
pub(super) async fn store_receipt_files(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let ids = if let Some(dl_id) = deadline_id {
        let deadline = Deadline::query()
            .filter(Deadline::id.eq(dl_id) & Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(legal_case.id))
            .first()
            .await?;
        if let Some(deadline) = deadline {
            Box::pin(store_deadline_proof_only(deadline, legal_case, actor, result)).await?
        } else {
            store_standalone_receipt(legal_case, actor, result).await?
        }
    } else {
        store_standalone_receipt(legal_case, actor, result).await?
    };

    Box::pin(store_evidence_screenshots(
        legal_case,
        actor,
        &result.evidence_screenshots,
    ))
    .await?;
    Ok(ids)
}

/// Advances the linked `InProgress` deadline to `Filed` ONLY after the filing package itself
/// has committed in `STATUS_FILED`.
pub(super) async fn advance_linked_deadline_after_filed(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    actor: &User,
    filing_proof_id: Option<i64>,
    filed_at: Timestamp,
) -> laravel::Result<()> {
    let (Some(dl_id), Some(proof_id)) = (deadline_id, filing_proof_id) else {
        return Ok(());
    };
    let Some(deadline) = Deadline::query()
        .filter(Deadline::id.eq(dl_id) & Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(legal_case.id))
        .first()
        .await?
    else {
        return Ok(());
    };
    if deadline.cancelled_at.is_none() && deadline.workflow() == WorkflowStatus::InProgress {
        Box::pin(deadline_workflow::mark_filed_with_proof(
            deadline, legal_case, actor, proof_id, filed_at,
        ))
        .await?;
    }
    Ok(())
}

async fn store_standalone_receipt(
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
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

async fn store_evidence_screenshots(
    legal_case: &LegalCase,
    actor: &User,
    screenshots: &[Vec<u8>],
) -> laravel::Result<()> {
    for (idx, bytes) in screenshots.iter().enumerate() {
        if bytes.is_empty() || bytes.len() > MAX_SCREENSHOT_BYTES {
            continue;
        }
        let Some(mime) = vault::sniff_mime(bytes) else {
            continue;
        };
        if !SCREENSHOT_MIMES.contains(&mime) {
            continue;
        }
        let title = format!("Evidência de protocolo #{}", idx + 1);
        Box::pin(vault::store_bytes(
            legal_case.firm_id,
            NewDocument {
                title: &title,
                kind: "evidence",
                legal_case_id: Some(legal_case.id),
                contact_id: legal_case.contact_id,
                uploaded_by_id: Some(actor.id),
                retention_obligation: true,
                source_filing_proof_id: None,
                record_upload: true,
            },
            bytes.clone(),
        ))
        .await?;
    }
    Ok(())
}

async fn store_deadline_proof_only(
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
    let proof = Box::pin(FilingProof::store(&deadline, legal_case, actor, new_proof)).await?;
    let vault_doc = vault::by_filing_proof(legal_case.firm_id, proof.id).await?;
    Ok((Some(proof.id), vault_doc.map(|d| d.id)))
}

pub(super) async fn finalize_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, claimed_revision)?;
    if locked.status != STATUS_SUBMITTING {
        return Err(laravel::abort_with(
            409,
            "O pacote não está mais em estado de protocolo em andamento.",
        ));
    }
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
             receipt_vault_document_id = $6, handoff_requires_court_check = FALSE,
             revision = revision + 1, updated_at = NOW()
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_attempt(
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
