//! Case-level unresolved handoff lookup and human court-check clearance (#436, #457).

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{STATUS_FILED, STATUS_SUBMITTING};
use crate::models::{FilingPackage, User};
use crate::services::court_filing::workflow_helpers::{
    check_revision, insert_activity_tx, lock_package, reject_submitting, stored_protocol_sha256,
};

const MIN_DISCARD_REASON_CHARS: usize = 5;
const MAX_DISCARD_REASON_CHARS: usize = 500;

#[derive(Clone, Debug, Serialize)]
pub struct UnresolvedCaseHandoff {
    pub package_id: i64,
    pub status: String,
    pub protocol_number: Option<String>,
    pub protocol_unconfirmed: bool,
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
        protocol_unconfirmed: p.protocol_unconfirmed,
        status: p.status,
    }))
}

/// Records that a human lawyer checked the court portal after an unclear attempt and found no filing.
/// Shorthand without a written reason (refuses when an unconfirmed protocol candidate is saved).
pub async fn record_handoff_court_check(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    confirmed_absent: bool,
) -> laravel::Result<FilingPackage> {
    record_handoff_court_check_with_reason(package, actor, expected_revision, confirmed_absent, None).await
}

/// Records that a human lawyer checked the court portal and found no filing (#436, #457):
/// - Confirmed protocol (`protocol_unconfirmed == false`): ALWAYS refused (upload the receipt).
/// - Unconfirmed candidate (`protocol_unconfirmed == true`): allowed ONLY with an explicit written
///   reason (5..=500 chars), clears the unconfirmed candidate, and records the reason + discarded
///   protocol hash in `activity_log`.
/// - No protocol saved: allowed with checkbox confirmation alone.
pub async fn record_handoff_court_check_with_reason(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    confirmed_absent: bool,
    reason: Option<&str>,
) -> laravel::Result<FilingPackage> {
    if !confirmed_absent {
        return Err(invalid(
            "confirmed_absent",
            "Confirme que você conferiu no portal do tribunal e que o protocolo não consta nos autos.",
        ));
    }
    let trimmed_reason = reason.map(str::trim).filter(|s| !s.is_empty());
    db::transaction(async |tx| {
        record_court_check_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            expected_revision,
            trimmed_reason,
        )
        .await
    })
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

const CLEAR_COURT_CHECK_SQL: &str = "UPDATE filing_packages
    SET handoff_requires_court_check = FALSE,
        protocol_number_encrypted = CASE WHEN protocol_unconfirmed THEN NULL ELSE protocol_number_encrypted END,
        secondary_protocol_encrypted = CASE WHEN protocol_unconfirmed THEN NULL ELSE secondary_protocol_encrypted END,
        protocol_unconfirmed = FALSE,
        court_checked_by_user_id = $1,
        court_checked_at = NOW(),
        court_check_reason_encrypted = COALESCE($2::text, court_check_reason_encrypted),
        revision = revision + 1,
        updated_at = NOW()
    WHERE firm_id = $3 AND id = $4";

async fn record_court_check_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
    reason: Option<&str>,
) -> laravel::Result<()> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    let discarded_sha = ensure_court_check_allowed(&locked, expected_revision, reason)?;
    let discarded_secondary_sha =
        stored_protocol_sha256(locked.secondary_protocol_encrypted.read("filing_packages", locked.id));
    let reason_encrypted = reason.map(crypt::encrypt_string).transpose()?;
    tx.query(CLEAR_COURT_CHECK_SQL)
        .bind(actor_id)
        .bind(reason_encrypted)
        .bind(locked.firm_id)
        .bind(locked.id)
        .update()
        .await?;
    let meta = build_court_check_audit_meta(actor_id, discarded_sha, discarded_secondary_sha, reason.is_some());
    insert_activity_tx(
        tx,
        locked.firm_id,
        actor_id,
        "filing_package.court_check_recorded",
        "filing_package",
        locked.id,
        meta,
    )
    .await
}

fn ensure_court_check_allowed(
    locked: &FilingPackage,
    expected_revision: i64,
    reason: Option<&str>,
) -> laravel::Result<Option<String>> {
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
    // A number that no key opens is a number.
    let Some(saved) = stored_protocol_sha256(locked.saved_protocol()) else {
        return Ok(None);
    };
    if !locked.protocol_unconfirmed {
        return Err(invalid(
            "handoff",
            "O tribunal já retornou um número de protocolo confirmado para este pacote. Não é possível declarar ausência de protocolo; confira no tribunal e registre o comprovante manualmente.",
        ));
    }
    validate_discard_reason(reason)?;
    Ok(Some(saved))
}

fn validate_discard_reason(reason: Option<&str>) -> laravel::Result<()> {
    let len = reason.map(|r| r.chars().count()).unwrap_or(0);
    if !(MIN_DISCARD_REASON_CHARS..=MAX_DISCARD_REASON_CHARS).contains(&len) {
        return Err(invalid(
            "reason",
            "Informe a justificativa por escrito (entre 5 e 500 caracteres) para descartar o número não confirmado após conferir nos autos.",
        ));
    }
    Ok(())
}

fn build_court_check_audit_meta(
    actor_id: i64,
    discarded_unconfirmed_protocol_sha256: Option<String>,
    discarded_secondary_protocol_sha256: Option<String>,
    has_discard_reason: bool,
) -> serde_json::Value {
    json!({
        "checked_by_user_id": actor_id,
        "discarded_unconfirmed_protocol_sha256": discarded_unconfirmed_protocol_sha256,
        "discarded_secondary_protocol_sha256": discarded_secondary_protocol_sha256,
        "has_discard_reason": has_discard_reason,
    })
}
