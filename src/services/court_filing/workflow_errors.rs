//! Filer error persistence and `submitting` status rollback helpers (#436).

use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_FAILED, ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, User};
use crate::services::court_filing::CourtFilerError;
use crate::services::court_filing::workflow_helpers::{
    check_revision, lock_package, log_package_event, reject_terminal,
};
use crate::services::court_filing::workflow_receipt::insert_attempt;
use crate::services::court_filing::workflow_submit::SubmitOutcome;

pub(super) struct ErrorAttemptCtx<'a> {
    pub claimed_revision: i64,
    pub previous_status: &'a str,
    pub channel: &'static str,
    pub protocol_encrypted: Option<&'a str>,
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

pub(super) async fn handle_filer_error(
    package: &FilingPackage,
    actor: &User,
    ctx: ErrorAttemptCtx<'_>,
    err: CourtFilerError,
) -> laravel::Result<SubmitOutcome> {
    let attempt_id = db::transaction(async |tx| {
        record_error_attempt_tx(tx, package.firm_id, package.id, actor.id, &ctx, &err).await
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

async fn record_error_attempt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    ctx: &ErrorAttemptCtx<'_>,
    err: &CourtFilerError,
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    check_revision(&locked, ctx.claimed_revision)?;
    let attempt_status = if err.handoff_required {
        ATTEMPT_STATUS_HANDOFF_REQUIRED
    } else {
        ATTEMPT_STATUS_FAILED
    };
    let att_id = insert_attempt(
        tx,
        locked.firm_id,
        locked.id,
        ctx.channel,
        actor_id,
        attempt_status,
        Some(err.code),
        None,
    )
    .await?;
    update_package_after_error_tx(
        tx,
        &locked,
        ctx.previous_status,
        err.handoff_required,
        ctx.protocol_encrypted,
    )
    .await?;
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
