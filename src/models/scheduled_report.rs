use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{EXPORT_DATA_PERMISSION, FirmUser, User};
use crate::services::reports;

pub const FREQUENCY_DAILY: &str = "daily";
pub const FREQUENCY_WEEKLY: &str = "weekly";
pub const FREQUENCY_MONTHLY: &str = "monthly";
pub const FREQUENCIES: [&str; 3] = [FREQUENCY_DAILY, FREQUENCY_WEEKLY, FREQUENCY_MONTHLY];

pub const RUN_STATUS_ENQUEUED: &str = "enqueued";
pub const RUN_STATUS_PARTIAL: &str = "partial";
pub const RUN_STATUS_SKIPPED: &str = "skipped";
pub const RUN_STATUS_FAILED: &str = "failed";

pub const SUBJECT_TYPE: &str = "ScheduledReport";

#[model(table = "scheduled_reports")]
pub struct ScheduledReport {
    pub id: i64,
    pub firm_id: i64,
    pub created_by_user_id: Option<i64>,
    pub name: String,
    pub report_tab: String,
    pub frequency: String,
    /// 0 = domingo .. 6 = sábado (`America/Sao_Paulo`), required for `weekly`.
    pub day_of_week: Option<i16>,
    /// 1..=28 (`America/Sao_Paulo`), required for `monthly`.
    pub day_of_month: Option<i16>,
    #[default]
    pub period_months: i32,
    pub responsible_user_id: Option<i64>,
    pub paused_at: Option<Timestamp>,
    pub last_run_at: Option<Timestamp>,
    pub next_run_at: Timestamp,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "scheduled_report_recipients")]
pub struct ScheduledReportRecipient {
    pub id: i64,
    pub firm_id: i64,
    pub scheduled_report_id: i64,
    pub user_id: i64,
    pub unsubscribed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[model(table = "scheduled_report_runs")]
pub struct ScheduledReportRun {
    pub id: i64,
    pub firm_id: i64,
    pub scheduled_report_id: i64,
    pub run_for_date: civil::Date,
    pub status: String,
    #[default]
    pub recipients_enqueued: i32,
    #[default]
    pub recipients_skipped: i32,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
}

pub struct ScheduledReportPolicy;

#[policy]
impl ScheduledReportPolicy {
    /// Firm-level capability to create or manage scheduled reports (`relatorios.ver` + `exportar.dados`).
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        has_base_schedule_permissions(user.id, firm_id).await
    }

    /// Managing a specific schedule also requires the tab's permission (`finance.view` / `jurimetria.ver`).
    pub async fn manage_report(user: &User, report: &ScheduledReport) -> bool {
        user_can_receive_tab(user.id, report.firm_id, &report.report_tab).await
    }

    /// Any active member of the firm may unsubscribe or re-subscribe themselves from a schedule.
    pub async fn unsubscribe_self(user: &User, report: &ScheduledReport) -> bool {
        FirmUser::active_in_firm(user.id, report.firm_id)
            .await
            .ok()
            .flatten()
            .is_some()
    }
}

async fn has_base_schedule_permissions(user_id: i64, firm_id: i64) -> bool {
    let has_reports = FirmUser::user_has_permission(user_id, firm_id, reports::PERMISSION)
        .await
        .unwrap_or(false);
    let has_export = FirmUser::user_has_permission(user_id, firm_id, EXPORT_DATA_PERMISSION)
        .await
        .unwrap_or(false);
    has_reports && has_export
}

/// Checks tab-specific extra permissions (`finance.view` for `financeiro`, `jurimetria.ver` for `exito`).
pub async fn user_has_tab_permission(user_id: i64, firm_id: i64, tab: &str) -> bool {
    match tab {
        "financeiro" => FirmUser::user_has_permission(user_id, firm_id, reports::FINANCE_PERMISSION)
            .await
            .unwrap_or(false),
        "exito" => FirmUser::user_has_permission(user_id, firm_id, reports::JURIMETRICS_PERMISSION)
            .await
            .unwrap_or(false),
        other => reports::TABS.contains(&other),
    }
}

/// Full send-time and management-time check: active membership + `relatorios.ver` + `exportar.dados` + tab permission.
pub async fn user_can_receive_tab(user_id: i64, firm_id: i64, tab: &str) -> bool {
    if !has_base_schedule_permissions(user_id, firm_id).await {
        return false;
    }
    user_has_tab_permission(user_id, firm_id, tab).await
}
