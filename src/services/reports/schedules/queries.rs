use std::collections::HashMap;

use laravel::db;
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::models::ScheduledReport;
use crate::models::scheduled_report::user_has_tab_permission;
use crate::services::mail_outbox::{CATEGORY_SCHEDULED_REPORT, OutboxFailureRow};

#[derive(Serialize)]
pub struct RecipientView {
    pub user_id: i64,
    pub name: String,
    pub unsubscribed_at: Option<Timestamp>,
}

#[derive(Serialize)]
pub struct RunView {
    pub id: i64,
    pub run_for_date: civil::Date,
    pub status: String,
    pub recipients_enqueued: i32,
    pub recipients_skipped: i32,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Serialize)]
pub struct ScheduledReportView {
    pub id: i64,
    pub name: String,
    pub report_tab: String,
    pub frequency: String,
    pub day_of_week: Option<i16>,
    pub day_of_month: Option<i16>,
    pub period_months: i32,
    pub responsible_user_id: Option<i64>,
    pub paused_at: Option<Timestamp>,
    pub last_run_at: Option<Timestamp>,
    pub next_run_at: Timestamp,
    pub last_error: Option<String>,
    pub recipients: Vec<RecipientView>,
    pub is_current_user_recipient: bool,
    pub current_user_unsubscribed: bool,
    pub recent_runs: Vec<RunView>,
}

#[derive(db::FromRow)]
struct RecipientRow {
    scheduled_report_id: i64,
    user_id: i64,
    name: String,
    unsubscribed_at: Option<Timestamp>,
}

#[derive(db::FromRow)]
struct RunRow {
    id: i64,
    scheduled_report_id: i64,
    run_for_date: civil::Date,
    status: String,
    recipients_enqueued: i32,
    recipients_skipped: i32,
    last_error: Option<String>,
    created_at: Timestamp,
}

/// Lists scheduled reports visible to `user_id` inside `firm_id`.
/// Managers see firm schedules for tabs they can access; non-managers see only their own subscriptions.
pub async fn list_for_user(firm_id: i64, user_id: i64, can_manage: bool) -> laravel::Result<Vec<ScheduledReportView>> {
    let schedules = load_schedules(firm_id, user_id, can_manage).await?;
    if schedules.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = schedules.iter().map(|s| s.id).collect();
    let mut recipients_map = load_recipients(firm_id, &ids).await?;
    let mut runs_map = if can_manage {
        load_recent_runs(firm_id, &ids).await?
    } else {
        HashMap::new()
    };

    Ok(schedules
        .into_iter()
        .map(|s| build_view(s, user_id, can_manage, &mut recipients_map, &mut runs_map))
        .collect())
}

fn build_view(
    s: ScheduledReport,
    user_id: i64,
    can_manage: bool,
    recipients_map: &mut HashMap<i64, Vec<RecipientView>>,
    runs_map: &mut HashMap<i64, Vec<RunView>>,
) -> ScheduledReportView {
    let mut recipients = recipients_map.remove(&s.id).unwrap_or_default();
    let current = recipients.iter().find(|r| r.user_id == user_id);
    let is_current_user_recipient = current.is_some();
    let current_user_unsubscribed = current.is_some_and(|r| r.unsubscribed_at.is_some());
    if !can_manage {
        recipients.retain(|r| r.user_id == user_id);
    }
    let recent_runs = runs_map.remove(&s.id).unwrap_or_default();

    ScheduledReportView {
        id: s.id,
        name: s.name,
        report_tab: s.report_tab,
        frequency: s.frequency,
        day_of_week: s.day_of_week,
        day_of_month: s.day_of_month,
        period_months: s.period_months,
        responsible_user_id: s.responsible_user_id,
        paused_at: s.paused_at,
        last_run_at: s.last_run_at,
        next_run_at: s.next_run_at,
        last_error: s.last_error,
        recipients,
        is_current_user_recipient,
        current_user_unsubscribed,
        recent_runs,
    }
}

async fn load_schedules(firm_id: i64, user_id: i64, can_manage: bool) -> laravel::Result<Vec<ScheduledReport>> {
    if can_manage {
        let all = db::query!(
            "SELECT * FROM scheduled_reports
             WHERE firm_id = {firm_id}
             ORDER BY id DESC"
        )
        .select_as::<ScheduledReport>()
        .await?;
        let mut allowed = Vec::with_capacity(all.len());
        for schedule in all {
            if user_has_tab_permission(user_id, firm_id, &schedule.report_tab).await {
                allowed.push(schedule);
            }
        }
        return Ok(allowed);
    }

    db::query!(
        "SELECT sr.* FROM scheduled_reports sr
         WHERE sr.firm_id = {firm_id}
           AND EXISTS (
               SELECT 1 FROM scheduled_report_recipients r
               WHERE r.firm_id = sr.firm_id AND r.scheduled_report_id = sr.id AND r.user_id = {user_id}
           )
         ORDER BY sr.id DESC"
    )
    .select_as::<ScheduledReport>()
    .await
}

async fn load_recipients(firm_id: i64, ids: &[i64]) -> laravel::Result<HashMap<i64, Vec<RecipientView>>> {
    let rows = db::query!(
        "SELECT r.scheduled_report_id, r.user_id, u.name, r.unsubscribed_at
         FROM scheduled_report_recipients r
         JOIN users u ON u.id = r.user_id
         WHERE r.firm_id = {firm_id} AND r.scheduled_report_id IN ({...ids})
         ORDER BY u.name ASC, r.id ASC"
    )
    .select_as::<RecipientRow>()
    .await?;

    let mut map: HashMap<i64, Vec<RecipientView>> = HashMap::new();
    for row in rows {
        map.entry(row.scheduled_report_id).or_default().push(RecipientView {
            user_id: row.user_id,
            name: row.name,
            unsubscribed_at: row.unsubscribed_at,
        });
    }
    Ok(map)
}

async fn load_recent_runs(firm_id: i64, ids: &[i64]) -> laravel::Result<HashMap<i64, Vec<RunView>>> {
    let rows = db::query!(
        "SELECT id, scheduled_report_id, run_for_date, status, recipients_enqueued,
                recipients_skipped, last_error, created_at
         FROM (
             SELECT r.*, ROW_NUMBER() OVER (PARTITION BY r.scheduled_report_id ORDER BY r.created_at DESC, r.id DESC) AS rn
             FROM scheduled_report_runs r
             WHERE r.firm_id = {firm_id} AND r.scheduled_report_id IN ({...ids})
         ) ranked
         WHERE rn <= 5
         ORDER BY created_at DESC, id DESC"
    )
    .select_as::<RunRow>()
    .await?;

    let mut map: HashMap<i64, Vec<RunView>> = HashMap::new();
    for row in rows {
        map.entry(row.scheduled_report_id).or_default().push(RunView {
            id: row.id,
            run_for_date: row.run_for_date,
            status: row.status,
            recipients_enqueued: row.recipients_enqueued,
            recipients_skipped: row.recipients_skipped,
            last_error: row.last_error,
            created_at: row.created_at,
        });
    }
    Ok(map)
}

/// Recent failed `mail_outbox` rows for scheduled reports only (metadata only, zero PII).
pub async fn recent_outbox_failures(
    firm_id: i64,
    user_id: i64,
    is_admin: bool,
) -> laravel::Result<Vec<OutboxFailureRow>> {
    let category = CATEGORY_SCHEDULED_REPORT;
    if is_admin {
        return db::query!(
            "SELECT id, category, status, attempts, max_attempts, last_error, updated_at
             FROM mail_outbox
             WHERE firm_id = {firm_id} AND category = {category} AND status = 'failed'
             ORDER BY updated_at DESC, id DESC
             LIMIT 10"
        )
        .select_as::<OutboxFailureRow>()
        .await;
    }

    db::query!(
        "SELECT id, category, status, attempts, max_attempts, last_error, updated_at
         FROM mail_outbox
         WHERE firm_id = {firm_id} AND recipient_user_id = {user_id}
           AND category = {category} AND status = 'failed'
         ORDER BY updated_at DESC, id DESC
         LIMIT 10"
    )
    .select_as::<OutboxFailureRow>()
    .await
}

/// Removes a departing member from scheduled report recipients, clears their references,
/// and pauses any active firm schedule left without active recipients (#222).
///
/// A report about the work of this person is paused and keeps them as its filter (#519): without the filter it would
/// send the work of the whole firm to its recipients.
pub async fn remove_member_from_schedules(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM scheduled_report_recipients WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!(
        "UPDATE scheduled_reports
         SET paused_at = COALESCE(paused_at, now()), updated_at = now()
         WHERE firm_id = {firm_id} AND responsible_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE scheduled_reports
         SET created_by_user_id = NULL, updated_at = now()
         WHERE firm_id = {firm_id} AND created_by_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE scheduled_reports sr
         SET paused_at = now(), updated_at = now()
         WHERE sr.firm_id = {firm_id}
           AND sr.paused_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM scheduled_report_recipients r
               WHERE r.firm_id = sr.firm_id
                 AND r.scheduled_report_id = sr.id
                 AND r.unsubscribed_at IS NULL
           )"
    )
    .update()
    .await?;
    Ok(())
}
