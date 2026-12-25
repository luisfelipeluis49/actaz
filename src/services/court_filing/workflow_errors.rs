//! Filer error persistence, late-error re-flagging, and `submitting` rollback helpers (#436).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_FAILED, ATTEMPT_STATUS_HANDOFF_REQUIRED, STATUS_FILED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, User};
use crate::services::court_filing::CourtFilerError;
use crate::services::court_filing::workflow_attempts::{NewAttempt, insert_attempt_tx};
use crate::services::court_filing::workflow_helpers::{
    check_revision, conflicting_protocol_sha256, insert_activity_tx, lock_package, protocol_sha256, reject_terminal,
};
use crate::services::court_filing::workflow_outcome::SubmitOutcome;

pub(super) struct ErrorAttemptCtx<'a> {
    pub claimed_revision: i64,
    pub previous_status: &'a str,
    pub channel: &'static str,
    pub protocol_plain: Option<&'a str>,
    pub protocol_encrypted: Option<&'a str>,
    pub protocol_unconfirmed: bool,
    pub secondary_protocol_plain: Option<&'a str>,
    /// Set when the answer waited on the storage disk (`workflow_unsaved`).
    pub recovery_key: Option<&'a str>,
    /// The court's date and time for `protocol_plain`.
    pub court_filed_at: Option<Timestamp>,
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
    let (updated_pkg, attempt) = db::transaction(async |tx| {
        record_error_attempt_tx(tx, package.firm_id, package.id, actor.id, &ctx, &err).await
    })
    .await?;
    if let Some(validation_err) = map_manual_validation_error(&err) {
        return Err(validation_err);
    }
    let error_code = err.code.to_string();
    if err.handoff_required {
        let secondary_protocol = err.secondary_protocol.or_else(|| {
            let answered = ctx.protocol_plain?;
            conflicting_protocol_sha256(updated_pkg.protocol_number_encrypted.as_deref(), answered)?;
            Some(answered.to_string())
        });
        return Ok(SubmitOutcome::HandoffRequired {
            package: updated_pkg,
            attempt,
            error_code,
            secondary_protocol,
            court_message: err.court_message,
        });
    }
    Ok(SubmitOutcome::Failed {
        package: updated_pkg,
        attempt,
        error_code,
    })
}

fn error_attempt<'a>(actor_id: i64, ctx: &ErrorAttemptCtx<'a>, err: &CourtFilerError) -> NewAttempt<'a> {
    NewAttempt {
        channel: ctx.channel,
        actor_user_id: actor_id,
        status: if err.handoff_required {
            ATTEMPT_STATUS_HANDOFF_REQUIRED
        } else {
            ATTEMPT_STATUS_FAILED
        },
        error_code: Some(err.code),
        protocol_plain: ctx.protocol_plain,
        secondary_protocol_plain: ctx.secondary_protocol_plain,
        recovery_key: ctx.recovery_key,
        court_filed_at: ctx.court_filed_at,
        ..NewAttempt::default()
    }
}

pub(super) async fn record_error_attempt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    ctx: &ErrorAttemptCtx<'_>,
    err: &CourtFilerError,
) -> laravel::Result<(FilingPackage, FilingAttempt)> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    let owns_claim = locked.status == STATUS_SUBMITTING && locked.revision == ctx.claimed_revision;
    if !err.handoff_required && !owns_claim && ctx.channel == "manual" {
        reject_terminal(&locked)?;
        check_revision(&locked, ctx.claimed_revision)?;
    }
    let attempt = insert_attempt_tx(tx, &locked, error_attempt(actor_id, ctx, err)).await?;
    if !err.handoff_required && !owns_claim {
        // Nothing was sent, but someone else moved the package on in the meantime: their state stays.
        log_error_activity_tx(tx, &locked, actor_id, attempt.id, ctx, err, None).await?;
        return Ok((locked, attempt));
    }
    let conflict_sha = ctx
        .protocol_plain
        .and_then(|plain| conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), plain))
        .or_else(|| ctx.secondary_protocol_plain.map(protocol_sha256));
    let secondary_encrypted = resolve_secondary_encrypted(&locked, ctx)?;
    let updated =
        update_package_after_error_tx(tx, &locked, ctx, secondary_encrypted.as_deref(), err.handoff_required).await?;
    log_error_activity_tx(tx, &updated, actor_id, attempt.id, ctx, err, conflict_sha).await?;
    Ok((updated, attempt))
}

fn resolve_secondary_encrypted(locked: &FilingPackage, ctx: &ErrorAttemptCtx<'_>) -> laravel::Result<Option<String>> {
    if let Some(second) = ctx.secondary_protocol_plain.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(Some(crypt::encrypt_string(second)?));
    }
    let Some(incoming) = ctx.protocol_plain else {
        return Ok(None);
    };
    if conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), incoming).is_some() {
        return Ok(Some(crypt::encrypt_string(incoming)?));
    }
    Ok(None)
}

async fn log_error_activity_tx(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    actor_id: i64,
    attempt_id: i64,
    ctx: &ErrorAttemptCtx<'_>,
    err: &CourtFilerError,
    second_protocol_sha256: Option<String>,
) -> laravel::Result<()> {
    let action = if err.handoff_required {
        "filing_package.handoff_required"
    } else {
        "filing_package.failed"
    };
    insert_activity_tx(
        tx,
        package.firm_id,
        actor_id,
        action,
        "filing_package",
        package.id,
        json!({
            "attempt_id": attempt_id,
            "channel": ctx.channel,
            "error_code": err.code,
            "protocol_unconfirmed": ctx.protocol_unconfirmed && ctx.protocol_encrypted.is_some(),
            "second_protocol_sha256": second_protocol_sha256,
        }),
    )
    .await
}

async fn update_package_after_error_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    ctx: &ErrorAttemptCtx<'_>,
    secondary_encrypted: Option<&str>,
    handoff_required: bool,
) -> laravel::Result<FilingPackage> {
    if handoff_required && locked.status == STATUS_FILED {
        return Ok(locked.clone());
    }
    if handoff_required {
        return flag_handoff_keeping_protocol_tx(
            tx,
            locked.firm_id,
            locked.id,
            ctx.protocol_encrypted,
            secondary_encrypted,
            ctx.protocol_unconfirmed,
        )
        .await;
    }
    tx.query(
        "UPDATE filing_packages
         SET status = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3
         RETURNING *",
    )
    .bind(ctx.previous_status)
    .bind(locked.firm_id)
    .bind(locked.id)
    .select_as::<FilingPackage>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
}

const FLAG_HANDOFF_SQL: &str = "UPDATE filing_packages
    SET status = $1,
        handoff_requires_court_check = TRUE,
        court_checked_by_user_id = NULL,
        court_checked_at = NULL,
        protocol_number_encrypted = CASE
            WHEN protocol_number_encrypted IS NULL THEN $2::text
            WHEN protocol_unconfirmed = TRUE AND $2::text IS NOT NULL AND $4 = FALSE THEN $2::text
            ELSE protocol_number_encrypted
        END,
        secondary_protocol_encrypted = COALESCE($3::text, secondary_protocol_encrypted),
        protocol_unconfirmed = CASE
            WHEN protocol_number_encrypted IS NULL THEN ($2::text IS NOT NULL AND $4)
            WHEN protocol_unconfirmed = TRUE AND $2::text IS NOT NULL AND $4 = FALSE THEN FALSE
            ELSE protocol_unconfirmed
        END,
        revision = revision + 1,
        updated_at = NOW()
    WHERE firm_id = $5 AND id = $6
    RETURNING *";

/// Marks the package `handoff_required` while preserving any already-saved confirmed protocol
/// and persisting any secondary distinct protocol encrypted so reloads never lose it (#457).
async fn flag_handoff_keeping_protocol_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    protocol_encrypted: Option<&str>,
    secondary_encrypted: Option<&str>,
    protocol_unconfirmed: bool,
) -> laravel::Result<FilingPackage> {
    tx.query(FLAG_HANDOFF_SQL)
        .bind(STATUS_HANDOFF_REQUIRED)
        .bind(protocol_encrypted)
        .bind(secondary_encrypted)
        .bind(protocol_unconfirmed)
        .bind(firm_id)
        .bind(package_id)
        .select_as::<FilingPackage>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(500))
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
