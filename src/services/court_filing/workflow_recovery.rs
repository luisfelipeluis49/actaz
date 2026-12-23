//! Recovery of stale `submitting` packages, late-reply recording, and court-check clearance (#436).

use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_FILED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User, record_activity};
use crate::services::court_filing::FilingSubmissionResult;
use crate::services::court_filing::workflow_helpers::{
    check_revision, lock_package, log_package_event, reject_submitting,
};
use crate::services::court_filing::workflow_receipt::{insert_attempt, store_receipt_files};
use crate::services::court_filing::workflow_submit::SubmitOutcome;

/// Packages stuck in `submitting` longer than this threshold are moved to `handoff_required`.
pub const STALE_SUBMITTING_MINUTES: i64 = 5;

const SYSTEM_RECOVERY_CHANNEL: &str = "system";
const STALLED_ERROR_CODE: &str = "submitting_stalled_timeout";
const LATE_REPLY_ERROR_CODE: &str = "late_reply_after_sweep";

#[derive(Clone, Debug, Serialize)]
pub struct UnresolvedCaseHandoff {
    pub package_id: i64,
    pub status: String,
    pub protocol_number: Option<String>,
}

/// Finds any other package on the same case (including a `cancelled` or `submitting` one)
/// that blocks confirming or sending a new package until resolved.
pub async fn find_unresolved_case_handoff(
    firm_id: i64,
    legal_case_id: i64,
    exclude_package_id: i64,
) -> laravel::Result<Option<UnresolvedCaseHandoff>> {
    let blocking_state = (FilingPackage::handoff_requires_court_check.eq(true)
        & FilingPackage::status.ne(STATUS_FILED))
        | FilingPackage::status.eq(STATUS_SUBMITTING);
    let row = FilingPackage::query()
        .filter(
            FilingPackage::firm_id.eq(firm_id)
                & FilingPackage::legal_case_id.eq(legal_case_id)
                & FilingPackage::id.ne(exclude_package_id)
                & blocking_state,
        )
        .order_by(FilingPackage::updated_at.desc())
        .order_by(FilingPackage::id.desc())
        .first()
        .await?;
    Ok(row.map(|p| UnresolvedCaseHandoff {
        package_id: p.id,
        protocol_number: p.protocol_number_text(),
        status: p.status,
    }))
}

/// Records that a human lawyer checked the court portal after an unclear attempt and found no filing.
/// Refuses when the court already returned a protocol number (in that case, upload the receipt).
/// Allowed on `cancelled` flagged packages so the lawyer can unblock new packages for the same case.
pub async fn record_handoff_court_check(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    confirmed_absent: bool,
) -> laravel::Result<FilingPackage> {
    if !confirmed_absent {
        return Err(invalid(
            "confirmed_absent",
            "Confirme que você conferiu no portal do tribunal e que o protocolo não consta nos autos.",
        ));
    }
    db::transaction(async |tx| {
        record_court_check_tx(tx, package.firm_id, package.id, actor.id, expected_revision).await
    })
    .await?;
    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.court_check_recorded",
        package.id,
        json!({ "checked_by_user_id": actor.id }),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

async fn record_court_check_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    ensure_court_check_allowed(&locked, expected_revision)?;
    tx.query(
        "UPDATE filing_packages
         SET handoff_requires_court_check = FALSE,
             court_checked_by_user_id = $1,
             court_checked_at = NOW(),
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(actor_id)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

fn ensure_court_check_allowed(locked: &FilingPackage, expected_revision: i64) -> laravel::Result<()> {
    if locked.status == STATUS_FILED {
        return Err(invalid("status", "Este pacote já foi protocolado."));
    }
    reject_submitting(locked)?;
    check_revision(locked, expected_revision)?;
    if !locked.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Este pacote não possui conferência pendente após envio inconclusivo.",
        ));
    }
    if locked.protocol_number_encrypted.is_some() {
        return Err(invalid(
            "handoff",
            "O tribunal já retornou um número de protocolo para este pacote. Não é possível declarar ausência de protocolo; confira no tribunal e registre o comprovante manualmente.",
        ));
    }
    Ok(())
}

/// Moves every `filing_packages` row stuck in `submitting` with `updated_at <= cutoff` to
/// `handoff_required`, locking rows with `FOR UPDATE SKIP LOCKED` so concurrent sweeps are safe.
pub async fn recover_stale_submitting_packages(cutoff: Timestamp) -> laravel::Result<u64> {
    let recovered = db::transaction(async |tx| recover_stale_tx(tx, cutoff).await).await?;
    for (firm_id, package_id, attempt_id) in &recovered {
        let _ = record_activity(
            Some(*firm_id),
            None,
            "filing_package.stalled_submitting_recovered",
            Some("filing_package"),
            Some(*package_id),
            json!({ "attempt_id": attempt_id, "error_code": STALLED_ERROR_CODE }),
        )
        .await;
    }
    Ok(recovered.len() as u64)
}

async fn recover_stale_tx(tx: &mut Transaction<'_>, cutoff: Timestamp) -> laravel::Result<Vec<(i64, i64, i64)>> {
    let rows: Vec<(i64, i64)> = tx
        .query(
            "SELECT firm_id, id
             FROM filing_packages
             WHERE status = $1 AND updated_at <= $2
             ORDER BY updated_at ASC
             LIMIT 100
             FOR UPDATE SKIP LOCKED",
        )
        .bind(STATUS_SUBMITTING)
        .bind(cutoff)
        .select_as::<(i64, i64)>()
        .await?;

    let mut out = Vec::with_capacity(rows.len());
    for (firm_id, package_id) in rows {
        let attempt_id = mark_stalled_handoff_tx(tx, firm_id, package_id).await?;
        out.push((firm_id, package_id, attempt_id));
    }
    Ok(out)
}

async fn mark_stalled_handoff_tx(tx: &mut Transaction<'_>, firm_id: i64, package_id: i64) -> laravel::Result<i64> {
    let attempt_id = tx
        .query(
            "INSERT INTO filing_attempts (
                firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256, created_at
            ) VALUES ($1,$2,$3,NULL,$4,$5,NULL,NOW())
            RETURNING id",
        )
        .bind(firm_id)
        .bind(package_id)
        .bind(SYSTEM_RECOVERY_CHANNEL)
        .bind(ATTEMPT_STATUS_HANDOFF_REQUIRED)
        .bind(STALLED_ERROR_CODE)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

    tx.query(
        "UPDATE filing_packages
         SET status = $1,
             handoff_requires_court_check = TRUE,
             court_checked_by_user_id = NULL,
             court_checked_at = NULL,
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(STATUS_HANDOFF_REQUIRED)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(attempt_id)
}

pub(super) struct LateReplyInput<'a> {
    pub channel: &'static str,
    pub protocol_encrypted: &'a str,
    pub receipt_sha256: &'a str,
    pub result: Option<&'a FilingSubmissionResult>,
    pub allow_deadline_proof: bool,
    pub stored_ids: Option<(Option<i64>, Option<i64>)>,
    pub storage_timeout: Duration,
}

/// Saves a late court reply's encrypted protocol number, receipt file (best-effort, bounded),
/// and attempt onto ANY unfiled row (even if swept, cancelled, or cleared & reconfirmed),
/// re-flagging `handoff_requires_court_check = TRUE` without marking the package or deadline `filed`.
pub(super) async fn record_late_reply_for_unfiled(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    input: LateReplyInput<'_>,
) -> laravel::Result<Option<SubmitOutcome>> {
    let stored_ids = resolve_late_reply_receipt_ids(package, legal_case, actor, &input).await;
    let maybe_attempt = db::transaction(async |tx| {
        record_late_reply_tx(tx, package.firm_id, package.id, actor.id, &input, stored_ids).await
    })
    .await?;
    let Some(attempt_id) = maybe_attempt else {
        return Ok(None);
    };
    log_late_reply_event(package, actor.id, attempt_id, input.channel, stored_ids).await?;
    Ok(Some(SubmitOutcome::HandoffRequired {
        package: FilingPackage::find_or_fail(package.id).await?,
        attempt: FilingAttempt::find_or_fail(attempt_id).await?,
        error_code: LATE_REPLY_ERROR_CODE.to_string(),
    }))
}

async fn log_late_reply_event(
    package: &FilingPackage,
    actor_id: i64,
    attempt_id: i64,
    channel: &'static str,
    (proof_id, vault_doc_id): (Option<i64>, Option<i64>),
) -> laravel::Result<()> {
    log_package_event(
        package.firm_id,
        actor_id,
        "filing_package.late_reply_recorded",
        package.id,
        json!({
            "attempt_id": attempt_id,
            "channel": channel,
            "error_code": LATE_REPLY_ERROR_CODE,
            "filing_proof_id": proof_id,
            "receipt_vault_document_id": vault_doc_id,
        }),
    )
    .await
}

async fn resolve_late_reply_receipt_ids(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    input: &LateReplyInput<'_>,
) -> (Option<i64>, Option<i64>) {
    if let Some(ids) = input.stored_ids {
        return ids;
    }
    let Some(result) = input.result else {
        return (None, None);
    };
    let deadline_id = if input.allow_deadline_proof {
        package.deadline_id
    } else {
        None
    };
    let future = Box::pin(store_receipt_files(
        package.firm_id,
        deadline_id,
        legal_case,
        actor,
        result,
    ));
    match tokio::time::timeout(input.storage_timeout, future).await {
        Ok(Ok(ids)) => ids,
        _ => (None, None),
    }
}

async fn record_late_reply_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    input: &LateReplyInput<'_>,
    stored_ids: (Option<i64>, Option<i64>),
) -> laravel::Result<Option<i64>> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.status == STATUS_FILED {
        return Ok(None);
    }
    let att_id = insert_attempt(
        tx,
        locked.firm_id,
        locked.id,
        input.channel,
        actor_id,
        ATTEMPT_STATUS_HANDOFF_REQUIRED,
        Some(LATE_REPLY_ERROR_CODE),
        Some(input.receipt_sha256),
    )
    .await?;
    update_package_late_reply_tx(tx, &locked, input.protocol_encrypted, stored_ids).await?;
    Ok(Some(att_id))
}

async fn update_package_late_reply_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    protocol_encrypted: &str,
    (filing_proof_id, receipt_vault_document_id): (Option<i64>, Option<i64>),
) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1,
             handoff_requires_court_check = TRUE,
             court_checked_by_user_id = NULL,
             court_checked_at = NULL,
             protocol_number_encrypted = COALESCE($2, protocol_number_encrypted),
             filing_proof_id = COALESCE($3, filing_proof_id),
             receipt_vault_document_id = COALESCE($4, receipt_vault_document_id),
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(STATUS_HANDOFF_REQUIRED)
    .bind(protocol_encrypted)
    .bind(filing_proof_id)
    .bind(receipt_vault_document_id)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}
