use laravel::db;
use laravel::model::create;
use serde_json::json;

use crate::models::{EXPORT_DATA_PERMISSION, ExportLog, FirmUser, record_activity};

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

pub async fn record_export(firm_id: i64, user_id: i64, export_kind: &str, row_count: usize) -> laravel::Result<()> {
    let count = i64::try_from(row_count).unwrap_or(i64::MAX);
    create!(ExportLog {
        firm_id,
        user_id: Some(user_id),
        export_kind: export_kind.to_string(),
        row_count: count,
        created_at: laravel::now().timestamp(),
    })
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

pub fn csv_cell(value: &str) -> String {
    crate::services::timesheets::csv_cell(value)
}
