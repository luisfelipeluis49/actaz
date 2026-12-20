use laravel::db::{self, FromRow, query};
use serde_json::json;

use super::{conflict, invalid};
use crate::models::legal_case::CASE_TYPE_JUDICIAL;
use crate::models::record_activity;

const MIN_REASON_CHARS: usize = 5;
const MAX_REASON_CHARS: usize = 500;
const CASE_SUBJECT_TYPE: &str = "LegalCase";
const STALE_CASE_MSG: &str = "Este processo foi alterado em outra aba. Recarregue a página e tente novamente.";

#[derive(FromRow)]
struct LockedCaseOptIn {
    is_sealed: bool,
    case_type: String,
    sealed_monitoring_opted_in: bool,
    revision: i64,
}

/// Records an Administrator's explicit opt-in to monitor a sealed judicial case (#204, ADR 0073 amendment).
/// Encrypts the justification at rest, checks the case `revision` under `FOR UPDATE`, and logs ids only.
pub async fn grant_sealed_opt_in(
    firm_id: i64,
    actor_user_id: i64,
    legal_case_id: i64,
    reason: &str,
    revision: i64,
) -> laravel::Result<()> {
    let trimmed = validate_opt_in_reason(reason)?;
    let encrypted_reason = laravel::crypt::encrypt_string(trimmed)?;
    db::transaction(async |_| {
        let row = lock_case_for_opt_in(firm_id, legal_case_id).await?;
        if !row.is_sealed || row.case_type != CASE_TYPE_JUDICIAL {
            return Err(laravel::abort_with(
                422,
                "Apenas processos judiciais sigilosos exigem autorização específica de monitoramento.",
            ));
        }
        if row.revision != revision {
            return Err(conflict(STALE_CASE_MSG));
        }
        persist_sealed_opt_in(firm_id, actor_user_id, legal_case_id, &encrypted_reason).await
    })
    .await
}

async fn persist_sealed_opt_in(
    firm_id: i64,
    actor_user_id: i64,
    legal_case_id: i64,
    encrypted_reason: &str,
) -> laravel::Result<()> {
    query!(
        "UPDATE legal_cases
            SET sealed_monitoring_opted_in = TRUE,
                sealed_monitoring_opted_in_at = now(),
                sealed_monitoring_opted_in_by = {actor_user_id},
                sealed_monitoring_reason_encrypted = {encrypted_reason},
                sealed_monitoring_revoked_at = NULL,
                sealed_monitoring_revoked_by = NULL,
                revision = revision + 1,
                updated_at = now()
            WHERE firm_id = {firm_id} AND id = {legal_case_id}"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "process_monitor.sealed_opt_in_granted",
        Some(CASE_SUBJECT_TYPE),
        Some(legal_case_id),
        json!({ "legal_case_id": legal_case_id }),
    )
    .await?;
    Ok(())
}

/// Revokes a sealed-case monitoring opt-in and deactivates any active monitor in the same transaction (#204).
/// Returns whether an active monitor was deactivated.
pub async fn revoke_sealed_opt_in(
    firm_id: i64,
    actor_user_id: i64,
    legal_case_id: i64,
    reason: Option<&str>,
    revision: i64,
) -> laravel::Result<bool> {
    if let Some(raw) = reason
        && raw.trim().chars().count() > MAX_REASON_CHARS
    {
        return Err(invalid("reason", "A justificativa deve ter no máximo 500 caracteres."));
    }
    db::transaction(async |_| {
        let row = lock_case_for_opt_in(firm_id, legal_case_id).await?;
        if !row.is_sealed || row.case_type != CASE_TYPE_JUDICIAL {
            return Err(laravel::abort_with(
                422,
                "Apenas processos judiciais sigilosos possuem autorização específica de monitoramento.",
            ));
        }
        if !row.sealed_monitoring_opted_in {
            return Err(laravel::abort_with(
                409,
                "A autorização de monitoramento sigiloso já foi revogada ou não está ativa.",
            ));
        }
        if row.revision != revision {
            return Err(conflict(STALE_CASE_MSG));
        }
        persist_sealed_opt_in_revocation(firm_id, actor_user_id, legal_case_id).await
    })
    .await
}

async fn persist_sealed_opt_in_revocation(
    firm_id: i64,
    actor_user_id: i64,
    legal_case_id: i64,
) -> laravel::Result<bool> {
    query!(
        "UPDATE legal_cases
            SET sealed_monitoring_opted_in = FALSE,
                sealed_monitoring_revoked_at = now(),
                sealed_monitoring_revoked_by = {actor_user_id},
                revision = revision + 1,
                updated_at = now()
            WHERE firm_id = {firm_id} AND id = {legal_case_id}"
    )
    .update()
    .await?;
    let deactivated = query!(
        "UPDATE process_monitors
            SET active = FALSE, revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id} AND active = TRUE"
    )
    .update()
    .await?;
    let monitor_deactivated = deactivated > 0;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "process_monitor.sealed_opt_in_revoked",
        Some(CASE_SUBJECT_TYPE),
        Some(legal_case_id),
        json!({ "legal_case_id": legal_case_id, "monitor_deactivated": monitor_deactivated }),
    )
    .await?;
    Ok(monitor_deactivated)
}

fn validate_opt_in_reason(reason: &str) -> laravel::Result<&str> {
    let trimmed = reason.trim();
    let len = trimmed.chars().count();
    if len < MIN_REASON_CHARS {
        return Err(invalid(
            "reason",
            "Informe uma justificativa com pelo menos 5 caracteres.",
        ));
    }
    if len > MAX_REASON_CHARS {
        return Err(invalid("reason", "A justificativa deve ter no máximo 500 caracteres."));
    }
    Ok(trimmed)
}

async fn lock_case_for_opt_in(firm_id: i64, legal_case_id: i64) -> laravel::Result<LockedCaseOptIn> {
    query!(
        "SELECT is_sealed, case_type, sealed_monitoring_opted_in, revision FROM legal_cases
            WHERE firm_id = {firm_id} AND id = {legal_case_id} FOR UPDATE"
    )
    .select_as::<LockedCaseOptIn>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}
