//! Protocol receipt persistence and atomic filing finalization (#212, #436, ADR 0015 & ADR 0079).

use laravel::db::Transaction;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::deadline_workflow::{self, WorkflowStatus};
use crate::models::filing_package::{ATTEMPT_STATUS_SUBMITTED, STATUS_FILED, STATUS_SUBMITTING};
use crate::models::filing_proof::NewFilingProof;
use crate::models::{Deadline, FilingAttempt, FilingPackage, FilingProof, LegalCase, User};
use crate::services::court_filing::FilingSubmissionResult;
use crate::services::court_filing::workflow_helpers::{
    check_revision, insert_activity_tx, lock_package, reject_terminal,
};
use crate::services::vault::{self, NewDocument};

pub(super) struct FiledRecord<'a> {
    pub channel: &'static str,
    pub protocol_encrypted: &'a str,
    pub receipt_sha256: &'a str,
    pub filed_at: Timestamp,
    pub filing_proof_id: Option<i64>,
    pub receipt_vault_document_id: Option<i64>,
}

pub(super) struct DeadlineFilingPlan {
    pub deadline_id: i64,
    pub legal_case_id: i64,
    pub filing_proof_id: i64,
    pub late: bool,
    pub time_zone: String,
}

pub(super) struct FinalizedFiling {
    pub package: FilingPackage,
    pub attempt: FilingAttempt,
    pub advanced_deadline: Option<Deadline>,
}

const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
const SCREENSHOT_MIMES: [&str; 2] = ["image/png", "image/jpeg"];

/// Stores the protocol receipt (as a `FilingProof` or standalone Vault document) and evidence
/// screenshots WITHOUT mutating the linked deadline's workflow status. The deadline advances
/// atomically inside `finalize_filed_tx` when the `FilingPackage` commits as `filed` (#436).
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

/// Computes read-only timezone/lateness inputs for advancing a linked `InProgress` deadline
/// inside `finalize_filed_tx`, so no fallible step runs after the filing commit.
pub(super) async fn prepare_deadline_filing_plan(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    filing_proof_id: Option<i64>,
    filed_at: Timestamp,
) -> laravel::Result<Option<DeadlineFilingPlan>> {
    let (Some(dl_id), Some(proof_id)) = (deadline_id, filing_proof_id) else {
        return Ok(None);
    };
    let Some(deadline) = Deadline::query()
        .filter(Deadline::id.eq(dl_id) & Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(legal_case.id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    if deadline.cancelled_at.is_some() || deadline.workflow() != WorkflowStatus::InProgress {
        return Ok(None);
    }
    let time_zone = deadline_workflow::court_time_zone(&deadline, legal_case).await?;
    let late = deadline_workflow::filed_after(filed_at, deadline.fatal_deadline, &time_zone)?;
    Ok(Some(DeadlineFilingPlan {
        deadline_id: deadline.id,
        legal_case_id: legal_case.id,
        filing_proof_id: proof_id,
        late,
        time_zone,
    }))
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

/// Atomically records the `submitted` attempt, marks the package `filed`, advances any linked
/// `InProgress` deadline to `filed`, and writes both `deadline.filed` and `filing_package.filed`
/// audit entries inside the same transaction.
pub(super) async fn finalize_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    record: &FiledRecord<'_>,
    deadline_plan: Option<&DeadlineFilingPlan>,
) -> laravel::Result<FinalizedFiling> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, claimed_revision)?;
    if locked.status != STATUS_SUBMITTING {
        return Err(laravel::abort_with(
            409,
            "O pacote não está mais em estado de protocolo em andamento.",
        ));
    }
    let attempt = insert_attempt_returning(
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
    let package = update_package_filed(tx, locked.firm_id, locked.id, actor_id, record).await?;
    let advanced_deadline = maybe_advance_deadline_tx(tx, locked.firm_id, actor_id, deadline_plan).await?;
    log_package_filed_tx(tx, locked.firm_id, actor_id, locked.id, attempt.id, record).await?;
    Ok(FinalizedFiling {
        package,
        attempt,
        advanced_deadline,
    })
}

async fn log_package_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    package_id: i64,
    attempt_id: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<()> {
    insert_activity_tx(
        tx,
        firm_id,
        actor_id,
        "filing_package.filed",
        "filing_package",
        package_id,
        json!({
            "attempt_id": attempt_id,
            "channel": record.channel,
            "filing_proof_id": record.filing_proof_id,
            "receipt_vault_document_id": record.receipt_vault_document_id,
        }),
    )
    .await
}

async fn maybe_advance_deadline_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    deadline_plan: Option<&DeadlineFilingPlan>,
) -> laravel::Result<Option<Deadline>> {
    let Some(plan) = deadline_plan else {
        return Ok(None);
    };
    let Some(locked_dl) = tx
        .query("SELECT * FROM deadlines WHERE id = $1 AND firm_id = $2 AND legal_case_id = $3 FOR UPDATE")
        .bind(plan.deadline_id)
        .bind(firm_id)
        .bind(plan.legal_case_id)
        .select_as::<Deadline>()
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    if locked_dl.cancelled_at.is_some() || locked_dl.workflow() != WorkflowStatus::InProgress {
        return Ok(None);
    }
    let updated = update_deadline_filed_tx(tx, locked_dl.id, firm_id).await?;
    log_deadline_filed_tx(tx, firm_id, actor_id, plan).await?;
    Ok(Some(updated))
}

async fn update_deadline_filed_tx(
    tx: &mut Transaction<'_>,
    deadline_id: i64,
    firm_id: i64,
) -> laravel::Result<Deadline> {
    tx.query(
        "UPDATE deadlines SET workflow_status = $1, updated_at = NOW()
         WHERE id = $2 AND firm_id = $3
         RETURNING *",
    )
    .bind(WorkflowStatus::Filed.as_str())
    .bind(deadline_id)
    .bind(firm_id)
    .select_as::<Deadline>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
}

async fn log_deadline_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    plan: &DeadlineFilingPlan,
) -> laravel::Result<()> {
    insert_activity_tx(
        tx,
        firm_id,
        actor_id,
        "deadline.filed",
        "deadline",
        plan.deadline_id,
        json!({
            "legal_case_id": plan.legal_case_id,
            "from": WorkflowStatus::InProgress.as_str(),
            "to": WorkflowStatus::Filed.as_str(),
            "filing_proof_id": plan.filing_proof_id,
            "after_fatal_deadline": plan.late,
            "time_zone": plan.time_zone,
        }),
    )
    .await
}

async fn update_package_filed(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    record: &FiledRecord<'_>,
) -> laravel::Result<FilingPackage> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, filed_by_user_id = $2, filed_at = $3,
             protocol_number_encrypted = $4, filing_proof_id = $5,
             receipt_vault_document_id = $6, handoff_requires_court_check = FALSE,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $7 AND id = $8
         RETURNING *",
    )
    .bind(STATUS_FILED)
    .bind(actor_id)
    .bind(record.filed_at)
    .bind(record.protocol_encrypted)
    .bind(record.filing_proof_id)
    .bind(record.receipt_vault_document_id)
    .bind(firm_id)
    .bind(package_id)
    .select_as::<FilingPackage>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
}

#[allow(clippy::too_many_arguments)]
async fn insert_attempt_returning(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    channel: &str,
    actor_user_id: i64,
    status: &str,
    error_code: Option<&str>,
    receipt_sha256: Option<&str>,
) -> laravel::Result<FilingAttempt> {
    tx.query(
        "INSERT INTO filing_attempts (
            firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256, created_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,NOW())
        RETURNING *",
    )
    .bind(firm_id)
    .bind(package_id)
    .bind(channel)
    .bind(actor_user_id)
    .bind(status)
    .bind(error_code)
    .bind(receipt_sha256)
    .select_as::<FilingAttempt>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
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
    Ok(insert_attempt_returning(
        tx,
        firm_id,
        package_id,
        channel,
        actor_user_id,
        status,
        error_code,
        receipt_sha256,
    )
    .await?
    .id)
}
