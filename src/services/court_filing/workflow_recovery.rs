//! Recovery of stale `submitting` packages and recorded court-check clearance after handoff (#436).

use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_FAILED, ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, User, record_activity};
use crate::services::court_filing::CourtFilerError;
use crate::services::court_filing::workflow_helpers::{
    check_revision, lock_package, log_package_event, reject_submitting, reject_terminal,
};
use crate::services::court_filing::workflow_receipt::insert_attempt;
use crate::services::court_filing::workflow_submit::SubmitOutcome;

/// Packages stuck in `submitting` longer than this threshold are moved to `handoff_required`.
pub const STALE_SUBMITTING_MINUTES: i64 = 5;

const SYSTEM_RECOVERY_CHANNEL: &str = "system";
const STALLED_ERROR_CODE: &str = "submitting_stalled_timeout";

/// Records that a human lawyer checked the court portal after an unclear attempt and found no filing.
/// Only after this record (who, when) may the package be submitted automatically again.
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
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    if !locked.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Este pacote não possui conferência pendente após envio inconclusivo.",
        ));
    }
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

pub(super) async fn revert_submitting_status(
    firm_id: i64,
    package_id: i64,
    claimed_revision: i64,
    previous_status: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(
            "UPDATE filing_packages
             SET status = $1, revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $2 AND id = $3 AND status = $4 AND revision = $5",
        )
        .bind(previous_status)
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn record_error_attempt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    previous_status: &str,
    channel: &'static str,
    err: &CourtFilerError,
    protocol_encrypted: Option<&str>,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, claimed_revision)?;
    let attempt_status = if err.handoff_required {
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
        attempt_status,
        Some(err.code),
        None,
    )
    .await?;
    update_package_after_error_tx(tx, &locked, previous_status, err.handoff_required, protocol_encrypted).await?;
    Ok(att_id)
}

async fn update_package_after_error_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    previous_status: &str,
    handoff_required: bool,
    protocol_encrypted: Option<&str>,
) -> laravel::Result<()> {
    if handoff_required {
        tx.query(
            "UPDATE filing_packages
             SET status = $1,
                 handoff_requires_court_check = TRUE,
                 court_checked_by_user_id = NULL,
                 court_checked_at = NULL,
                 protocol_number_encrypted = COALESCE($2, protocol_number_encrypted),
                 revision = revision + 1,
                 updated_at = NOW()
             WHERE firm_id = $3 AND id = $4",
        )
        .bind(STATUS_HANDOFF_REQUIRED)
        .bind(protocol_encrypted)
        .bind(locked.firm_id)
        .bind(locked.id)
        .update()
        .await?;
        return Ok(());
    }
    tx.query(
        "UPDATE filing_packages
         SET status = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(previous_status)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

pub(super) struct ErrorAttemptCtx<'a> {
    pub claimed_revision: i64,
    pub previous_status: &'a str,
    pub channel: &'static str,
    pub protocol_encrypted: Option<&'a str>,
}

pub(super) async fn handle_filer_error(
    package: &FilingPackage,
    actor: &User,
    ctx: ErrorAttemptCtx<'_>,
    err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    let attempt_id = db::transaction(async |tx| {
        record_error_attempt_tx(
            tx,
            package.firm_id,
            package.id,
            actor.id,
            ctx.claimed_revision,
            ctx.previous_status,
            ctx.channel,
            &err,
            ctx.protocol_encrypted,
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
        json!({ "attempt_id": attempt_id, "channel": ctx.channel, "error_code": err.code }),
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
