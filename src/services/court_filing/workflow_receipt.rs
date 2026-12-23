//! Pre-storage deadline precheck and atomic filing finalization (#212, #436, ADR 0015 & ADR 0079).

use laravel::db::Transaction;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::deadline_workflow::{self, WorkflowStatus};
use crate::models::filing_package::{ATTEMPT_STATUS_SUBMITTED, STATUS_FILED, STATUS_SUBMITTING};
use crate::models::{Deadline, FilingAttempt, FilingPackage, LegalCase};
use crate::services::court_filing::workflow_claim::MANIFEST_V1_NOT_COMPARABLE;
use crate::services::court_filing::workflow_helpers::{
    check_revision, conflicting_protocol_sha256, insert_activity_tx, lock_package, reject_terminal,
    replaced_unconfirmed_protocol_sha256,
};

pub(super) struct FiledRecord<'a> {
    pub channel: &'static str,
    pub protocol_plain: &'a str,
    pub protocol_encrypted: &'a str,
    pub receipt_sha256: &'a str,
    pub filed_at: Timestamp,
    pub filing_proof_id: Option<i64>,
    pub receipt_vault_document_id: Option<i64>,
    pub manifest_drifted: bool,
    pub manifest_verification: &'static str,
}

pub(super) struct DeadlinePrecheck {
    pub deadline_id: i64,
    pub legal_case_id: i64,
    pub late: bool,
    pub time_zone: String,
}

impl DeadlinePrecheck {
    pub(super) fn into_plan(self, filing_proof_id: i64) -> DeadlineFilingPlan {
        DeadlineFilingPlan {
            deadline_id: self.deadline_id,
            legal_case_id: self.legal_case_id,
            filing_proof_id,
            late: self.late,
            time_zone: self.time_zone,
        }
    }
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

struct FiledAuditMeta {
    attempt_id: i64,
    second_protocol_sha256: Option<String>,
    replaced_unconfirmed_protocol_sha256: Option<String>,
}

/// Runs all fallible deadline/timezone lookups BEFORE any receipt file or `FilingProof` is stored.
pub(super) async fn prepare_deadline_precheck(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    filed_at: Timestamp,
) -> laravel::Result<Option<DeadlinePrecheck>> {
    let Some(dl_id) = deadline_id else {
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
    Ok(Some(DeadlinePrecheck {
        deadline_id: deadline.id,
        legal_case_id: legal_case.id,
        late,
        time_zone,
    }))
}

/// Atomically records the `submitted` attempt, marks the package `filed` (never overwriting an
/// already-saved protocol), advances any linked `InProgress` deadline, and writes both audit entries.
pub(super) async fn finalize_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    record: &FiledRecord<'_>,
    deadline_plan: Option<&DeadlineFilingPlan>,
) -> laravel::Result<FinalizedFiling> {
    let locked = lock_claimed_for_finalize_tx(tx, firm_id, package_id, claimed_revision).await?;
    let replaced_unconfirmed_sha = replaced_unconfirmed_protocol_sha256(&locked, record.protocol_plain);
    let conflict_sha = finalize_conflict_sha(&locked, record.protocol_plain);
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
    let audit = FiledAuditMeta {
        attempt_id: attempt.id,
        second_protocol_sha256: conflict_sha,
        replaced_unconfirmed_protocol_sha256: replaced_unconfirmed_sha,
    };
    log_package_filed_tx(tx, locked.firm_id, actor_id, locked.id, record, &audit).await?;
    Ok(FinalizedFiling {
        package,
        attempt,
        advanced_deadline,
    })
}

fn finalize_conflict_sha(locked: &FilingPackage, protocol_plain: &str) -> Option<String> {
    if locked.protocol_unconfirmed {
        return None;
    }
    conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), protocol_plain)
}

async fn lock_claimed_for_finalize_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    claimed_revision: i64,
) -> laravel::Result<FilingPackage> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, claimed_revision)?;
    if locked.status != STATUS_SUBMITTING {
        return Err(laravel::abort_with(
            409,
            "O pacote não está mais em estado de protocolo em andamento.",
        ));
    }
    Ok(locked)
}

async fn log_package_filed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    package_id: i64,
    record: &FiledRecord<'_>,
    audit: &FiledAuditMeta,
) -> laravel::Result<()> {
    let changed_field = if record.manifest_verification == MANIFEST_V1_NOT_COMPARABLE {
        serde_json::Value::Null
    } else {
        json!(record.manifest_drifted)
    };
    insert_activity_tx(
        tx,
        firm_id,
        actor_id,
        "filing_package.filed",
        "filing_package",
        package_id,
        json!({
            "attempt_id": audit.attempt_id,
            "channel": record.channel,
            "filing_proof_id": record.filing_proof_id,
            "receipt_vault_document_id": record.receipt_vault_document_id,
            "second_protocol_sha256": audit.second_protocol_sha256,
            "manifest_changed_since_confirmation": changed_field,
            "manifest_verification": record.manifest_verification,
            "replaced_unconfirmed_protocol": audit.replaced_unconfirmed_protocol_sha256.is_some(),
            "replaced_unconfirmed_protocol_sha256": audit.replaced_unconfirmed_protocol_sha256,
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
             protocol_number_encrypted = CASE
                 WHEN protocol_unconfirmed THEN $4
                 ELSE COALESCE(protocol_number_encrypted, $4)
             END,
             secondary_protocol_encrypted = NULL,
             protocol_unconfirmed = FALSE,
             filing_proof_id = $5,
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
pub(super) async fn insert_attempt_returning(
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
