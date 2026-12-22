//! WhatsApp Cloud API Utility-template delivery for `collection_outbox` (#437, ADR 0040, ADR 0057).

use std::sync::Arc;

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::services::channel_capture;
use crate::services::whatsapp::meta::{MetaWhatsappClient, WhatsappError, WhatsappErrorKind};
use crate::services::whatsapp::templates::{TEMPLATE_LANGUAGE_PT_BR, validate_template_send};
use crate::services::whatsapp::{WhatsappTransport, retention};

use super::super::reminders::is_within_send_window;
use super::{
    ClaimedOutbox, CollectionDeliveryReport, PrecheckOutcome, ValidatedRow, load_and_validate_tx, local_time,
    mark_cancelled_tx, mark_failed_tx, next_window_timestamp_tx, release_to_pending_tx, retry_backoff_seconds,
};

pub const DUE_DATE_UTILITY_TEMPLATE: &str = "lembrete_vencimento_fatura";

struct WhatsappDispatchPlan {
    outbox_id: i64,
    firm_id: i64,
    title_id: i64,
    thread_id: i64,
    to_phone: String,
    due_date_br: String,
    timezone: String,
    attempt_num: i32,
    max_attempts: i32,
    phone_number_id: String,
    access_token: String,
    verify_token: String,
}

#[derive(FromRow)]
struct ConnectionRow {
    phone_number_id: String,
    access_token_encrypted: Encrypted<String>,
    verify_token_encrypted: Encrypted<String>,
    status: String,
}

#[derive(FromRow)]
struct OptedInThread {
    id: i64,
    phone_encrypted: Encrypted<String>,
}

enum PrepareOutcome {
    Dispatch(WhatsappDispatchPlan),
    Deferred,
    Cancelled,
    Failed,
    Released,
}

pub(super) async fn process_claimed(
    claimed: &ClaimedOutbox,
    now: Timestamp,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Arc<dyn WhatsappTransport>,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    let outcome = db::transaction(async |tx| prepare_tx(tx, claimed, now, whatsapp_config).await).await?;
    let plan = match outcome {
        PrepareOutcome::Dispatch(plan) => plan,
        PrepareOutcome::Deferred => {
            report.deferred += 1;
            return Ok(());
        }
        PrepareOutcome::Cancelled => {
            report.cancelled += 1;
            return Ok(());
        }
        PrepareOutcome::Failed => {
            report.failed += 1;
            return Ok(());
        }
        PrepareOutcome::Released => return Ok(()),
    };
    dispatch_and_record(plan, whatsapp_config, whatsapp_transport, report).await
}

async fn prepare_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    now: Timestamp,
    whatsapp_config: &WhatsappConfig,
) -> laravel::Result<PrepareOutcome> {
    let row = match load_and_validate_tx(tx, claimed, now).await? {
        PrecheckOutcome::Ready(row) => row,
        PrecheckOutcome::Deferred => return Ok(PrepareOutcome::Deferred),
        PrecheckOutcome::Cancelled => return Ok(PrepareOutcome::Cancelled),
        PrecheckOutcome::Released => return Ok(PrepareOutcome::Released),
    };
    let local = local_time(now, &row.contact_timezone)?;
    if row.offset_days > 0 || local.date() > row.due_on {
        mark_cancelled_tx(tx, row.firm_id, row.outbox_id, "whatsapp_pos_vencimento", now).await?;
        return Ok(PrepareOutcome::Cancelled);
    }
    let Some(conn) = load_connected_meta_tx(tx, row.firm_id, whatsapp_config).await? else {
        mark_failed_tx(tx, row.firm_id, row.outbox_id, "whatsapp_nao_conectado", now).await?;
        return Ok(PrepareOutcome::Failed);
    };
    let thread = match load_opted_in_thread_tx(tx, &row).await? {
        Ok(thread) => thread,
        Err(reason) => {
            mark_failed_tx(tx, row.firm_id, row.outbox_id, reason, now).await?;
            return Ok(PrepareOutcome::Failed);
        }
    };
    let plan = mark_dispatch_started_tx(tx, &row, conn, thread, now).await?;
    Ok(PrepareOutcome::Dispatch(plan))
}

async fn load_connected_meta_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    whatsapp_config: &WhatsappConfig,
) -> laravel::Result<Option<ConnectionRow>> {
    if !whatsapp_config.is_meta_provider() {
        return Ok(None);
    }
    let conn = tx
        .query(
            "SELECT phone_number_id, access_token_encrypted, verify_token_encrypted, status
             FROM whatsapp_connections
             WHERE firm_id = $1",
        )
        .bind(firm_id)
        .select_one_as::<ConnectionRow>()
        .await?;
    let valid = conn.filter(|c| {
        c.status == "connected"
            && !c.phone_number_id.trim().is_empty()
            && !c.access_token_encrypted.as_str().trim().is_empty()
    });
    Ok(valid)
}

async fn load_opted_in_thread_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
) -> laravel::Result<Result<OptedInThread, &'static str>> {
    if row.contact_phone.as_deref().is_none_or(|p| p.trim().is_empty()) {
        return Ok(Err("contato_sem_canal"));
    }
    if channel_capture::is_whatsapp_opted_out_tx(tx, row.firm_id, row.contact_id).await? {
        return Ok(Err("whatsapp_opt_out"));
    }
    let thread = tx
        .query(
            "SELECT id, phone_encrypted
             FROM whatsapp_threads
             WHERE firm_id = $1
               AND contact_id = $2
               AND opted_in_at IS NOT NULL
               AND (opted_out_at IS NULL OR opted_in_at > opted_out_at)
             ORDER BY opted_in_at DESC, last_message_at DESC NULLS LAST, id DESC
             LIMIT 1",
        )
        .bind(row.firm_id)
        .bind(row.contact_id)
        .select_one_as::<OptedInThread>()
        .await?;
    match thread {
        Some(t) if !t.phone_encrypted.as_str().trim().is_empty() => Ok(Ok(t)),
        _ => Ok(Err("whatsapp_sem_opt_in")),
    }
}

async fn mark_dispatch_started_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
    conn: ConnectionRow,
    thread: OptedInThread,
    now: Timestamp,
) -> laravel::Result<WhatsappDispatchPlan> {
    let attempt_num = row.attempts + 1;
    let due_date_br = format!(
        "{:02}/{:02}/{:04}",
        row.due_on.day(),
        row.due_on.month(),
        row.due_on.year()
    );
    let summary = format!("[Modelo: {DUE_DATE_UTILITY_TEMPLATE}] {due_date_br}");
    tx.query(
        "UPDATE collection_outbox
         SET attempts = $3,
             dispatched_at = $4,
             body = $5,
             snapshot_due_on = $6,
             snapshot_outstanding_cents = $7,
             updated_at = $4
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(row.firm_id)
    .bind(row.outbox_id)
    .bind(attempt_num)
    .bind(now)
    .bind(summary)
    .bind(row.due_on)
    .bind(row.outstanding_cents)
    .update()
    .await?;
    Ok(build_dispatch_plan(row, conn, thread, due_date_br, attempt_num))
}

fn build_dispatch_plan(
    row: &ValidatedRow,
    conn: ConnectionRow,
    thread: OptedInThread,
    due_date_br: String,
    attempt_num: i32,
) -> WhatsappDispatchPlan {
    WhatsappDispatchPlan {
        outbox_id: row.outbox_id,
        firm_id: row.firm_id,
        title_id: row.title_id,
        thread_id: thread.id,
        to_phone: thread.phone_encrypted.as_str().trim().to_string(),
        due_date_br,
        timezone: row.contact_timezone.clone(),
        attempt_num,
        max_attempts: row.max_attempts,
        phone_number_id: conn.phone_number_id,
        access_token: conn.access_token_encrypted.as_str().to_string(),
        verify_token: conn.verify_token_encrypted.as_str().to_string(),
    }
}

async fn dispatch_and_record(
    plan: WhatsappDispatchPlan,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Arc<dyn WhatsappTransport>,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    let params = vec![plan.due_date_br.clone()];
    let (spec, sanitized) = validate_template_send(DUE_DATE_UTILITY_TEMPLATE, TEMPLATE_LANGUAGE_PT_BR, &params)?;
    let client = MetaWhatsappClient::new(
        &whatsapp_config.graph_base_url,
        plan.phone_number_id.clone(),
        plan.access_token.clone(),
        plan.verify_token.clone(),
        whatsapp_transport,
    );
    let result = client
        .send_template_detailed(&plan.to_phone, spec.name, spec.language, &sanitized)
        .await;
    let now = laravel::now().timestamp();
    match result {
        Ok(wamid) if !wamid.trim().is_empty() => {
            record_sent(&plan, wamid, &sanitized, now).await?;
            report.whatsapp_sent += 1;
        }
        Ok(_) => {
            record_unconfirmed(&plan, now).await?;
            report.unconfirmed += 1;
        }
        Err(err) => record_error(&plan, err, now, report).await?,
    }
    Ok(())
}

async fn record_sent(
    plan: &WhatsappDispatchPlan,
    wamid: String,
    sanitized_params: &[String],
    now: Timestamp,
) -> laravel::Result<()> {
    retention::record_system_template_sent(
        plan.firm_id,
        plan.thread_id,
        wamid.clone(),
        DUE_DATE_UTILITY_TEMPLATE,
        sanitized_params,
    )
    .await?;
    db::query!(
        "UPDATE collection_outbox
         SET status = 'enviado',
             sent_at = {now},
             external_message_id = {wamid},
             claimed_at = NULL,
             failure_reason = NULL,
             updated_at = {now}
         WHERE firm_id = {plan.firm_id} AND id = {plan.outbox_id}"
    )
    .update()
    .await?;
    let meta = json!({"outbox_id": plan.outbox_id, "channel": "whatsapp"});
    db::query!(
        "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES({plan.firm_id}, NULL, 'finance.collection_outbox.sent', 'FinanceTitle', {plan.title_id}, {meta}, {now})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn record_unconfirmed(plan: &WhatsappDispatchPlan, now: Timestamp) -> laravel::Result<()> {
    db::query!(
        "UPDATE collection_outbox
         SET status = 'nao_confirmado',
             failure_reason = 'whatsapp_nao_confirmado',
             claimed_at = NULL,
             updated_at = {now}
         WHERE firm_id = {plan.firm_id} AND id = {plan.outbox_id}"
    )
    .update()
    .await?;
    let meta = json!({"outbox_id": plan.outbox_id, "channel": "whatsapp"});
    db::query!(
        "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES({plan.firm_id}, NULL, 'finance.collection_outbox.unconfirmed', 'FinanceTitle', {plan.title_id}, {meta}, {now})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn record_error(
    plan: &WhatsappDispatchPlan,
    err: WhatsappError,
    now: Timestamp,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    if err.is_unconfirmed() {
        record_unconfirmed(plan, now).await?;
        report.unconfirmed += 1;
        return Ok(());
    }
    if err.is_retryable() && plan.attempt_num < plan.max_attempts {
        schedule_retry(plan, &err, now).await?;
        report.retried += 1;
        return Ok(());
    }
    let reason = map_permanent_reason(&err, plan.attempt_num >= plan.max_attempts);
    db::transaction(async |tx| mark_failed_tx(tx, plan.firm_id, plan.outbox_id, reason, now).await).await?;
    report.failed += 1;
    Ok(())
}

async fn schedule_retry(plan: &WhatsappDispatchPlan, err: &WhatsappError, now: Timestamp) -> laravel::Result<()> {
    let wait = retry_backoff_seconds(plan.attempt_num).max(err.backoff_seconds(plan.attempt_num as u32) as i64);
    let candidate = now + wait.seconds();
    let local = local_time(candidate, &plan.timezone)?;
    db::transaction(async |tx| {
        let next_at = if is_within_send_window(&local) {
            candidate
        } else {
            next_window_timestamp_tx(tx, &local, &plan.timezone).await?
        };
        release_to_pending_tx(tx, plan.firm_id, plan.outbox_id, next_at, now).await
    })
    .await
}

fn map_permanent_reason(err: &WhatsappError, exhausted: bool) -> &'static str {
    if err.is_retryable() && exhausted {
        return "tentativas_esgotadas";
    }
    match err.kind {
        WhatsappErrorKind::InvalidToken { .. } | WhatsappErrorKind::NetworkDisabled => "whatsapp_nao_conectado",
        _ => "provedor_rejeitou",
    }
}
