//! WhatsApp Cloud API Utility-template delivery for `collection_outbox` (#437, ADR 0040, ADR 0057).

use std::sync::Arc;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::models::WhatsappConnection;
use crate::services::channel_capture;
use crate::services::whatsapp::meta::{MetaWhatsappClient, WhatsappError, WhatsappErrorKind};
use crate::services::whatsapp::sender::is_same_number;
use crate::services::whatsapp::templates::{TEMPLATE_LANGUAGE_PT_BR, validate_template_send};
use crate::services::whatsapp::{WhatsappTransport, retention};
use crate::support::lenient_encrypted::LenientEncrypted;

use super::super::window::{is_within_send_window, local_time, next_window_timestamp};
use super::{
    ClaimedOutbox, CollectionDeliveryReport, PrecheckOutcome, ValidatedRow, load_and_validate_tx,
    mark_cancelled_claimed_tx, mark_failed_claimed_tx, release_to_pending_claimed_tx, retry_backoff_seconds,
};

pub const DUE_DATE_UTILITY_TEMPLATE: &str = "lembrete_vencimento_fatura";

struct WhatsappDispatchPlan {
    claimed: ClaimedOutbox,
    title_id: i64,
    contact_id: i64,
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
struct OptedInThread {
    id: i64,
    phone_encrypted: LenientEncrypted<String>,
}

impl OptedInThread {
    /// The number of the conversation; `None` when no key opens it.
    fn phone(&self) -> Option<&str> {
        let phone = self.phone_encrypted.read("whatsapp_threads", self.id);
        Some(phone.ok().flatten()?.as_str())
    }
}

enum PrepareOutcome {
    Dispatch(Box<WhatsappDispatchPlan>),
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
        PrepareOutcome::Dispatch(plan) => *plan,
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
        mark_cancelled_claimed_tx(tx, claimed, "whatsapp_pos_vencimento", now).await?;
        return Ok(PrepareOutcome::Cancelled);
    }
    prepare_whatsapp_plan_tx(tx, claimed, &row, now, whatsapp_config).await
}

async fn prepare_whatsapp_plan_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    row: &ValidatedRow,
    now: Timestamp,
    whatsapp_config: &WhatsappConfig,
) -> laravel::Result<PrepareOutcome> {
    let Some(conn) = load_connected_meta(row.firm_id, whatsapp_config).await? else {
        mark_failed_claimed_tx(
            tx,
            row.firm_id,
            row.outbox_id,
            &row.claim_token,
            "whatsapp_nao_conectado",
            now,
        )
        .await?;
        return Ok(PrepareOutcome::Failed);
    };
    let thread = match load_opted_in_thread_tx(tx, row).await? {
        Ok(thread) => thread,
        Err(reason) => {
            mark_failed_claimed_tx(tx, row.firm_id, row.outbox_id, &row.claim_token, reason, now).await?;
            return Ok(PrepareOutcome::Failed);
        }
    };
    match mark_dispatch_started_tx(tx, claimed, row, conn, thread, now).await? {
        Some(plan) => Ok(PrepareOutcome::Dispatch(Box::new(plan))),
        None => Ok(PrepareOutcome::Released),
    }
}

/// Runs in the transaction that is open. A token that no key opens is no connection (#519).
async fn load_connected_meta(
    firm_id: i64,
    whatsapp_config: &WhatsappConfig,
) -> laravel::Result<Option<WhatsappConnection>> {
    if !whatsapp_config.is_meta_provider() {
        return Ok(None);
    }
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?;
    Ok(conn.filter(|conn| !conn.phone_number_id.trim().is_empty() && conn.live_token().is_some()))
}

async fn load_opted_in_thread_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
) -> laravel::Result<Result<OptedInThread, &'static str>> {
    let Some(contact_phone) = row.contact_phone.as_deref().filter(|typed| !typed.trim().is_empty()) else {
        return Ok(Err("contato_sem_canal"));
    };
    if channel_capture::is_whatsapp_opted_out_tx(tx, row.firm_id, row.contact_id).await? {
        return Ok(Err("whatsapp_opt_out"));
    }
    let threads = tx
        .query(
            "SELECT id, phone_encrypted
             FROM whatsapp_threads
             WHERE firm_id = $1
               AND contact_id = $2
               AND opted_in_at IS NOT NULL
               AND (opted_out_at IS NULL OR opted_in_at > opted_out_at)
             ORDER BY opted_in_at DESC, last_message_at DESC NULLS LAST, id DESC",
        )
        .bind(row.firm_id)
        .bind(row.contact_id)
        .select_as::<OptedInThread>()
        .await?;
    if threads.is_empty() {
        return Ok(Err("whatsapp_sem_opt_in"));
    }
    Ok(thread_of_phone(threads, contact_phone))
}

fn thread_of_phone(threads: Vec<OptedInThread>, contact_phone: &str) -> Result<OptedInThread, &'static str> {
    let is_unreadable = threads.iter().any(|thread| thread.phone().is_none());
    let mut threads = threads.into_iter();
    let same = threads.find(|thread| thread.phone().is_some_and(|phone| is_same_number(contact_phone, phone)));
    same.ok_or(if is_unreadable {
        "whatsapp_numero_ilegivel"
    } else {
        "destinatario_alterado"
    })
}

const MARK_DISPATCH_SQL: &str = "UPDATE collection_outbox
    SET attempts = $4, dispatched_at = $5, body = $6,
        snapshot_due_on = $7, snapshot_outstanding_cents = $8, updated_at = $5
    WHERE firm_id = $1 AND id = $2
      AND status = 'processando' AND claim_token = $3 AND dispatched_at IS NULL";

async fn mark_dispatch_started_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    row: &ValidatedRow,
    conn: WhatsappConnection,
    thread: OptedInThread,
    now: Timestamp,
) -> laravel::Result<Option<WhatsappDispatchPlan>> {
    let attempt_num = row.attempts + 1;
    let due_date_br = format!(
        "{:02}/{:02}/{:04}",
        row.due_on.day(),
        row.due_on.month(),
        row.due_on.year()
    );
    let summary = format!("[Modelo: {DUE_DATE_UTILITY_TEMPLATE}] {due_date_br}");
    let updated = tx
        .query(MARK_DISPATCH_SQL)
        .bind(row.firm_id)
        .bind(row.outbox_id)
        .bind(&claimed.claim_token)
        .bind(attempt_num)
        .bind(now)
        .bind(summary)
        .bind(row.due_on)
        .bind(row.outstanding_cents)
        .update()
        .await?;
    if updated == 0 {
        return Ok(None);
    }
    Ok(Some(build_dispatch_plan(
        claimed.clone(),
        row,
        conn,
        thread,
        due_date_br,
        attempt_num,
    )))
}

fn build_dispatch_plan(
    claimed: ClaimedOutbox,
    row: &ValidatedRow,
    conn: WhatsappConnection,
    thread: OptedInThread,
    due_date_br: String,
    attempt_num: i32,
) -> WhatsappDispatchPlan {
    WhatsappDispatchPlan {
        claimed,
        title_id: row.title_id,
        contact_id: row.contact_id,
        thread_id: thread.id,
        to_phone: thread.phone().unwrap_or_default().trim().to_string(),
        due_date_br,
        timezone: row.contact_timezone.clone(),
        attempt_num,
        max_attempts: row.max_attempts,
        phone_number_id: conn.phone_number_id.clone(),
        access_token: conn.live_token().unwrap_or_default().to_string(),
        verify_token: conn.verify_token_or_empty().to_string(),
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
            if record_sent(&plan, wamid, &sanitized, now).await? {
                report.whatsapp_sent += 1;
            }
        }
        Ok(_) => {
            if record_unconfirmed(&plan, now).await? {
                report.unconfirmed += 1;
            }
        }
        Err(err) => record_error(&plan, err, now, report).await?,
    }
    Ok(())
}

/// Persists `enviado` and `external_message_id` FIRST so secondary bookkeeping failures can never hide an accepted send.
async fn record_sent(
    plan: &WhatsappDispatchPlan,
    wamid: String,
    sanitized_params: &[String],
    now: Timestamp,
) -> laravel::Result<bool> {
    let updated = db::query!(
        "UPDATE collection_outbox
         SET status = 'enviado',
             sent_at = {now},
             external_message_id = {wamid},
             claimed_at = NULL,
             claim_token = NULL,
             failure_reason = NULL,
             updated_at = {now}
         WHERE firm_id = {plan.claimed.firm_id} AND id = {plan.claimed.id}
           AND status = 'processando' AND claim_token = {plan.claimed.claim_token}"
    )
    .update()
    .await?;
    if updated == 0 {
        tracing::warn!(
            firm_id = plan.claimed.firm_id,
            outbox_id = plan.claimed.id,
            title_id = plan.title_id,
            "collection outbox row not updated after accepted WhatsApp send"
        );
        return Ok(false);
    }
    record_sent_bookkeeping(plan, wamid, sanitized_params, now).await;
    Ok(true)
}

async fn record_sent_bookkeeping(
    plan: &WhatsappDispatchPlan,
    wamid: String,
    sanitized_params: &[String],
    now: Timestamp,
) {
    let contact_active = db::query!(
        "SELECT EXISTS(SELECT 1 FROM contacts WHERE firm_id = {plan.claimed.firm_id} AND id = {plan.contact_id} AND anonymized_at IS NULL)"
    )
    .scalar::<bool>()
    .await
    .ok()
    .flatten()
    .unwrap_or(false);
    if contact_active
        && retention::record_system_template_sent(
            plan.claimed.firm_id,
            plan.thread_id,
            wamid,
            DUE_DATE_UTILITY_TEMPLATE,
            sanitized_params,
        )
        .await
        .is_err()
    {
        tracing::warn!(
            firm_id = plan.claimed.firm_id,
            outbox_id = plan.claimed.id,
            thread_id = plan.thread_id,
            "failed to store WhatsApp message bookkeeping after accepted send"
        );
    }
    let meta = json!({"outbox_id": plan.claimed.id, "channel": "whatsapp"});
    let _ = db::query!(
        "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES({plan.claimed.firm_id}, NULL, 'finance.collection_outbox.sent', 'FinanceTitle', {plan.title_id}, {meta}, {now})"
    )
    .insert()
    .await;
}

async fn record_unconfirmed(plan: &WhatsappDispatchPlan, now: Timestamp) -> laravel::Result<bool> {
    let updated = db::query!(
        "UPDATE collection_outbox
         SET status = 'nao_confirmado',
             failure_reason = 'whatsapp_nao_confirmado',
             claimed_at = NULL,
             claim_token = NULL,
             updated_at = {now}
         WHERE firm_id = {plan.claimed.firm_id} AND id = {plan.claimed.id}
           AND status = 'processando' AND claim_token = {plan.claimed.claim_token}"
    )
    .update()
    .await?;
    if updated == 0 {
        tracing::warn!(
            firm_id = plan.claimed.firm_id,
            outbox_id = plan.claimed.id,
            title_id = plan.title_id,
            "collection outbox row not updated for unconfirmed WhatsApp send"
        );
        return Ok(false);
    }
    let meta = json!({"outbox_id": plan.claimed.id, "channel": "whatsapp"});
    let _ = db::query!(
        "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES({plan.claimed.firm_id}, NULL, 'finance.collection_outbox.unconfirmed', 'FinanceTitle', {plan.title_id}, {meta}, {now})"
    )
    .insert()
    .await;
    Ok(true)
}

async fn record_error(
    plan: &WhatsappDispatchPlan,
    err: WhatsappError,
    now: Timestamp,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    if err.is_unconfirmed() {
        if record_unconfirmed(plan, now).await? {
            report.unconfirmed += 1;
        }
        return Ok(());
    }
    if err.is_retryable() && plan.attempt_num < plan.max_attempts {
        if schedule_retry(plan, &err, now).await? > 0 {
            report.retried += 1;
        }
        return Ok(());
    }
    let reason = map_permanent_reason(&err, plan.attempt_num >= plan.max_attempts);
    let updated = db::transaction(async |tx| {
        mark_failed_claimed_tx(
            tx,
            plan.claimed.firm_id,
            plan.claimed.id,
            &plan.claimed.claim_token,
            reason,
            now,
        )
        .await
    })
    .await?;
    if updated > 0 {
        report.failed += 1;
    }
    Ok(())
}

async fn schedule_retry(plan: &WhatsappDispatchPlan, err: &WhatsappError, now: Timestamp) -> laravel::Result<u64> {
    let wait = retry_backoff_seconds(plan.attempt_num).max(err.backoff_seconds(plan.attempt_num as u32) as i64);
    let candidate = now + wait.seconds();
    let local = local_time(candidate, &plan.timezone)?;
    let next_at = if is_within_send_window(&local) {
        candidate
    } else {
        next_window_timestamp(&local, &plan.timezone)?
    };
    db::transaction(async |tx| release_to_pending_claimed_tx(tx, &plan.claimed, next_at, now).await).await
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
