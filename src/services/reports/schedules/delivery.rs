use laravel::db;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::models::record_activity;
use crate::models::scheduled_report::{
    RUN_STATUS_ENQUEUED, RUN_STATUS_FAILED, RUN_STATUS_PARTIAL, RUN_STATUS_SKIPPED, SUBJECT_TYPE, user_can_receive_tab,
};
use crate::services::export_guard;
use crate::services::mail_outbox::{self, CATEGORY_SCHEDULED_REPORT, NewOutboxMail};
use crate::services::reports::{self, Period, TabReport};
use crate::services::stagnation::sao_paulo_date;
use crate::support::deadlines::format_date_br;

use super::timing::{compute_next_run_at, period_for_months};

const CLAIM_LIMIT: i64 = 50;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RunSummary {
    pub schedules_claimed: u64,
    pub recipients_enqueued: u64,
    pub recipients_skipped: u64,
}

#[derive(db::FromRow)]
struct ClaimedSchedule {
    id: i64,
    firm_id: i64,
    name: String,
    report_tab: String,
    frequency: String,
    day_of_week: Option<i16>,
    day_of_month: Option<i16>,
    period_months: i32,
    responsible_user_id: Option<i64>,
}

#[derive(db::FromRow)]
struct ActiveRecipient {
    user_id: i64,
    email: String,
}

/// Claims due active schedules in bounded batches until drained and enqueues per-recipient reports via `mail_outbox`.
pub async fn run_due_schedules(now: Timestamp) -> laravel::Result<RunSummary> {
    let run_for_date = sao_paulo_date(now)?;
    let mut summary = RunSummary::default();

    loop {
        let claimed = claim_due_schedules(now).await?;
        if claimed.is_empty() {
            break;
        }
        summary.schedules_claimed += claimed.len() as u64;
        for schedule in &claimed {
            let (enqueued, skipped) = execute_schedule(schedule, run_for_date).await?;
            summary.recipients_enqueued += enqueued;
            summary.recipients_skipped += skipped;
        }
    }

    Ok(summary)
}

async fn claim_due_schedules(now: Timestamp) -> laravel::Result<Vec<ClaimedSchedule>> {
    db::transaction(async |tx| {
        let rows = tx
            .query(
                "SELECT id, firm_id, name, report_tab, frequency, day_of_week, day_of_month,
                        period_months, responsible_user_id
                 FROM scheduled_reports
                 WHERE paused_at IS NULL AND next_run_at <= $1
                 ORDER BY next_run_at ASC, id ASC
                 LIMIT $2
                 FOR UPDATE SKIP LOCKED",
            )
            .bind(now)
            .bind(CLAIM_LIMIT)
            .select_as::<ClaimedSchedule>()
            .await?;

        for row in &rows {
            let next_run = compute_next_run_at(now, &row.frequency, row.day_of_week, row.day_of_month)?;
            tx.query(
                "UPDATE scheduled_reports
                 SET next_run_at = $1, last_run_at = $2, updated_at = $2
                 WHERE firm_id = $3 AND id = $4",
            )
            .bind(next_run)
            .bind(now)
            .bind(row.firm_id)
            .bind(row.id)
            .update()
            .await?;
        }
        Ok(rows)
    })
    .await
}

async fn execute_schedule(schedule: &ClaimedSchedule, run_for_date: Date) -> laravel::Result<(u64, u64)> {
    let Some(run_id) = claim_daily_run(schedule, run_for_date).await? else {
        // Usual after a change of the schedule on the same day. After a lost connection, the row can also be our own,
        // sent twice, and then nobody sends this report (ADR 0092).
        tracing::warn!(
            schedule_id = schedule.id,
            %run_for_date,
            "scheduled report not sent: this day already has a run; check that its e-mails exist"
        );
        return Ok((0, 0));
    };

    let recipients = active_recipients(schedule.firm_id, schedule.id).await?;
    let period = period_for_months(run_for_date, schedule.period_months);
    let mut enqueued = 0_i32;
    let mut skipped = 0_i32;
    let mut last_error: Option<String> = None;

    for recipient in &recipients {
        match deliver_to_recipient(schedule, recipient, &period, run_for_date).await {
            Ok(true) => enqueued += 1,
            Ok(false) => skipped += 1,
            Err(_) => {
                skipped += 1;
                last_error = Some("Falha ao preparar entrega para um ou mais destinatários.".to_string());
            }
        }
    }

    let status = resolve_run_status(enqueued, skipped, last_error.is_some());
    finalize_run(schedule, run_id, status, enqueued, skipped, last_error.as_deref()).await?;
    audit_execution(schedule, run_id, run_for_date, status, enqueued, skipped).await?;

    Ok((enqueued as u64, skipped as u64))
}

async fn claim_daily_run(schedule: &ClaimedSchedule, run_for_date: Date) -> laravel::Result<Option<i64>> {
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO scheduled_report_runs (
            firm_id, scheduled_report_id, run_for_date, status, recipients_enqueued, recipients_skipped, created_at
         )
         VALUES ({schedule.firm_id}, {schedule.id}, {run_for_date}, 'skipped', 0, 0, {now})
         ON CONFLICT (scheduled_report_id, run_for_date) DO NOTHING
         RETURNING id"
    )
    .scalar::<i64>()
    .await
}

async fn active_recipients(firm_id: i64, schedule_id: i64) -> laravel::Result<Vec<ActiveRecipient>> {
    db::query!(
        "SELECT r.user_id, u.email
         FROM scheduled_report_recipients r
         JOIN users u ON u.id = r.user_id
         WHERE r.firm_id = {firm_id}
           AND r.scheduled_report_id = {schedule_id}
           AND r.unsubscribed_at IS NULL
           AND u.deleted_at IS NULL
         ORDER BY r.id ASC"
    )
    .select_as::<ActiveRecipient>()
    .await
}

async fn deliver_to_recipient(
    schedule: &ClaimedSchedule,
    recipient: &ActiveRecipient,
    period: &Period,
    run_for_date: Date,
) -> laravel::Result<bool> {
    if !user_can_receive_tab(recipient.user_id, schedule.firm_id, &schedule.report_tab).await {
        return Ok(false);
    }

    let report = Box::pin(reports::build(
        recipient.user_id,
        schedule.firm_id,
        &schedule.report_tab,
        period,
        schedule.responsible_user_id,
        run_for_date,
    ))
    .await?;

    let csv = reports::to_csv(&report);
    let (subject, body) = format_email(schedule, &report, period, &csv, run_for_date);
    let enqueued = enqueue_report_mail(schedule, recipient, run_for_date, subject, body).await?;

    if enqueued {
        let export_kind = format!("scheduled_report_{}", schedule.report_tab);
        export_guard::record_scheduled_export(schedule.firm_id, recipient.user_id, &export_kind, report.rows.len())
            .await?;
    }

    Ok(enqueued)
}

async fn enqueue_report_mail(
    schedule: &ClaimedSchedule,
    recipient: &ActiveRecipient,
    run_for_date: Date,
    subject: String,
    body: String,
) -> laravel::Result<bool> {
    let dedupe_key = format!("scheduled_report:{}:{}:{run_for_date}", schedule.id, recipient.user_id);
    let inserted = mail_outbox::enqueue_and_dispatch(NewOutboxMail {
        firm_id: schedule.firm_id,
        recipient_user_id: Some(recipient.user_id),
        recipient_email: recipient.email.clone(),
        subject,
        text_body: body,
        category: CATEGORY_SCHEDULED_REPORT.to_string(),
        dedupe_key: Some(dedupe_key),
    })
    .await?;
    Ok(inserted.is_some())
}

fn resolve_run_status(enqueued: i32, skipped: i32, has_error: bool) -> &'static str {
    if enqueued > 0 && skipped == 0 {
        RUN_STATUS_ENQUEUED
    } else if enqueued > 0 {
        RUN_STATUS_PARTIAL
    } else if has_error {
        RUN_STATUS_FAILED
    } else {
        RUN_STATUS_SKIPPED
    }
}

async fn finalize_run(
    schedule: &ClaimedSchedule,
    run_id: i64,
    status: &str,
    enqueued: i32,
    skipped: i32,
    last_error: Option<&str>,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE scheduled_report_runs
         SET status = {status}, recipients_enqueued = {enqueued}, recipients_skipped = {skipped},
             last_error = {last_error}
         WHERE firm_id = {schedule.firm_id} AND id = {run_id}"
    )
    .update()
    .await?;

    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE scheduled_reports
         SET last_error = {last_error}, updated_at = {now}
         WHERE firm_id = {schedule.firm_id} AND id = {schedule.id}"
    )
    .update()
    .await?;

    Ok(())
}

async fn audit_execution(
    schedule: &ClaimedSchedule,
    run_id: i64,
    run_for_date: Date,
    status: &str,
    enqueued: i32,
    skipped: i32,
) -> laravel::Result<()> {
    record_activity(
        Some(schedule.firm_id),
        None,
        "reports.schedule.executed",
        Some(SUBJECT_TYPE),
        Some(schedule.id),
        json!({
            "scheduled_report_id": schedule.id,
            "run_id": run_id,
            "run_for_date": run_for_date,
            "report_tab": schedule.report_tab,
            "status": status,
            "recipients_enqueued": enqueued,
            "recipients_skipped": skipped,
        }),
    )
    .await?;
    Ok(())
}

fn format_email(
    schedule: &ClaimedSchedule,
    report: &TabReport,
    period: &Period,
    csv: &str,
    run_for_date: Date,
) -> (String, String) {
    let date_br = format_date_br(run_for_date);
    let tab_label = tab_label_pt(&schedule.report_tab);
    let subject = format!(
        "[ActaZ] Relatório agendado: {} ({tab_label}) — {date_br}",
        schedule.name
    );

    let mut lines = vec![
        format!("Relatório agendado: {}", schedule.name),
        format!("Aba: {tab_label}"),
        format!("Período: {} a {}", period.filters.de(), period.filters.ate()),
        format!("Data de referência: {date_br}"),
        String::new(),
        "Resumo dos indicadores:".to_string(),
    ];

    for metric in &report.metrics {
        lines.push(format!(
            "- {}: {}",
            metric.label,
            format_metric_value(metric.format, &metric.value)
        ));
    }

    lines.push(String::new());
    lines.push("Dados (CSV):".to_string());
    lines.push(csv.trim_end().to_string());
    lines.push(String::new());
    lines.push("Para pausar este agendamento ou cancelar sua inscrição, acesse /erp/relatorios.".to_string());

    (subject, lines.join("\n"))
}

fn format_metric_value(format: &str, value: &Value) -> String {
    match value {
        Value::Null => "—".to_string(),
        Value::Number(num) => format_numeric_metric(format, num.as_i64()),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn format_numeric_metric(format: &str, value: Option<i64>) -> String {
    let Some(n) = value else {
        return "—".to_string();
    };
    let sign = if n < 0 { "-" } else { "" };
    let abs = n.unsigned_abs();
    match format {
        "brl" => format!("{sign}R$ {},{:02}", abs / 100, abs % 100),
        "pct_bp" => format!("{sign}{},{:02}%", abs / 100, abs % 100),
        "days" => format!("{n} dia(s)"),
        _ => n.to_string(),
    }
}

fn tab_label_pt(tab: &str) -> &'static str {
    match tab {
        "kpis" => "KPIs",
        "tarefas" => "Tarefas",
        "financeiro" => "Financeiro",
        "conversao" => "Conversão",
        "perdas" => "Perdas",
        "exito" => "Taxa de êxito",
        _ => "Relatório",
    }
}
