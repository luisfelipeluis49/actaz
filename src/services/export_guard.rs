use laravel::db;
use serde_json::json;

use crate::models::{EXPORT_DATA_PERMISSION, FirmUser, record_activity};

pub const MAX_EXPORTS_PER_MINUTE: i64 = 10;

pub async fn authorize_and_check_rate_limit(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let allowed = FirmUser::user_has_permission(user_id, firm_id, EXPORT_DATA_PERMISSION)
        .await
        .unwrap_or(false);
    if !allowed {
        return Err(laravel::abort(403));
    }
    check_rate_limit_only(firm_id, user_id).await
}

pub async fn check_rate_limit_only(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let recent_count = db::query!(
        "SELECT COUNT(*) FROM export_logs
         WHERE firm_id = {firm_id} AND user_id = {user_id} AND created_at > NOW() - INTERVAL '1 minute'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    if recent_count >= MAX_EXPORTS_PER_MINUTE {
        return Err(laravel::abort_with(
            429,
            "Limite de exportações por minuto atingido. Aguarde antes de exportar novamente.",
        ));
    }

    Ok(())
}

/// Atomically claims a per-user export slot inside a transaction (serialized by a per-user
/// advisory lock + `INSERT ... SELECT WHERE count < 10 RETURNING id`), preventing TOCTOU races.
pub async fn record_export(firm_id: i64, user_id: i64, export_kind: &str, row_count: usize) -> laravel::Result<()> {
    let count = i64::try_from(row_count).unwrap_or(i64::MAX);
    if claim_export_slot(firm_id, user_id, export_kind, count).await?.is_none() {
        return Err(laravel::abort_with(
            429,
            "Limite de exportações por minuto atingido. Aguarde antes de exportar novamente.",
        ));
    }

    record_activity(
        Some(firm_id),
        Some(user_id),
        "data.exported",
        Some("export"),
        None,
        json!({
            "export_kind": export_kind,
            "row_count": count,
        }),
    )
    .await?;

    Ok(())
}

/// Logs a system-scheduled export to `export_logs` and `activity_log` without consuming the
/// interactive 10/min per-user cap (so >10 schedules firing together do not drop deliveries).
pub async fn record_scheduled_export(
    firm_id: i64,
    user_id: i64,
    export_kind: &str,
    row_count: usize,
) -> laravel::Result<()> {
    let count = i64::try_from(row_count).unwrap_or(i64::MAX);
    db::query!(
        "INSERT INTO export_logs (firm_id, user_id, export_kind, row_count, created_at)
         VALUES ({firm_id}, {user_id}, {export_kind}, {count}, NOW())"
    )
    .statement()
    .await?;

    record_activity(
        Some(firm_id),
        Some(user_id),
        "data.exported",
        Some("export"),
        None,
        json!({
            "export_kind": export_kind,
            "row_count": count,
        }),
    )
    .await?;

    Ok(())
}

async fn claim_export_slot(firm_id: i64, user_id: i64, export_kind: &str, count: i64) -> laravel::Result<Option<i64>> {
    let kind = export_kind.to_string();
    let max_per_min = MAX_EXPORTS_PER_MINUTE;
    db::transaction(async |_| {
        let lock_key = firm_id.wrapping_mul(1_000_003) ^ user_id;
        db::query!("SELECT pg_advisory_xact_lock({lock_key})")
            .statement()
            .await?;

        let id = db::query!(
            "INSERT INTO export_logs (firm_id, user_id, export_kind, row_count, created_at)
             SELECT {firm_id}, {user_id}, {kind}, {count}, NOW()
             WHERE (
                 SELECT COUNT(*) FROM export_logs
                 WHERE firm_id = {firm_id} AND user_id = {user_id} AND created_at > NOW() - INTERVAL '1 minute'
             ) < {max_per_min}
             RETURNING id"
        )
        .scalar::<i64>()
        .await?;

        Ok(id)
    })
    .await
}

pub fn csv_cell(value: &str) -> String {
    crate::services::timesheets::csv_cell(value)
}
