//! Delivery worker for `collection_outbox` (#437, ADR 0040, ADR 0057).

mod cancel;
mod email;
mod whatsapp;

pub use cancel::{
    cancel_closed_titles_outbox, cancel_contact_outbox_on_erasure, cancel_contact_outbox_on_merge_tx,
    cancel_title_outbox_tx,
};
pub use email::{
    CollectionMailGate, mark_email_outbox_failed, mark_email_outbox_sent, verify_collection_mail_for_delivery,
};

use std::sync::Arc;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::services::whatsapp::WhatsappTransport;

use super::reminders::{is_within_send_window, next_window_slot};

pub const BACKLOG_MAX_AGE_HOURS: i64 = 48;
const STALE_PROCESSING_SECONDS: i64 = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollectionDeliveryReport {
    pub expired: u64,
    pub claimed: u64,
    pub email_enqueued: u64,
    pub whatsapp_sent: u64,
    pub deferred: u64,
    pub cancelled: u64,
    pub retried: u64,
    pub failed: u64,
    pub unconfirmed: u64,
}

#[derive(FromRow)]
pub(super) struct ClaimedOutbox {
    pub id: i64,
    pub firm_id: i64,
    pub channel: String,
}

#[derive(FromRow)]
pub(super) struct ValidatedRow {
    pub outbox_id: i64,
    pub firm_id: i64,
    pub title_id: i64,
    pub contact_id: i64,
    pub offset_days: i16,
    pub attempts: i32,
    pub max_attempts: i32,
    pub due_on: Date,
    pub outstanding_cents: i64,
    pub firm_name: String,
    pub firm_phone: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub contact_timezone: String,
}

pub(super) enum PrecheckOutcome {
    Ready(ValidatedRow),
    Deferred,
    Cancelled,
    Released,
}

/// Expires stale backlog rows, recovers crashed claims, claims due rows atomically, and dispatches them.
pub async fn deliver_batch(
    limit: i64,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Arc<dyn WhatsappTransport>,
) -> laravel::Result<CollectionDeliveryReport> {
    let now = laravel::now().timestamp();
    let expired = expire_old_backlog(now).await?;
    let unconfirmed_recovered = recover_stale_claims(now).await?;
    let claimed = claim_rows(now, limit).await?;
    let mut report = CollectionDeliveryReport {
        expired,
        claimed: claimed.len() as u64,
        unconfirmed: unconfirmed_recovered,
        ..CollectionDeliveryReport::default()
    };
    for row in claimed {
        if row.channel == "email" {
            email::process_claimed(&row, now, &mut report).await?;
        } else if row.channel == "whatsapp" {
            whatsapp::process_claimed(&row, now, whatsapp_config, Arc::clone(&whatsapp_transport), &mut report).await?;
        }
    }
    Ok(report)
}

async fn expire_old_backlog(now: Timestamp) -> laravel::Result<u64> {
    let cutoff = now - BACKLOG_MAX_AGE_HOURS.hours();
    db::query!(
        "UPDATE collection_outbox
         SET status = 'cancelado',
             failure_reason = 'backlog_expirado',
             claimed_at = NULL,
             updated_at = {now}
         WHERE status = 'pendente' AND created_at < {cutoff}"
    )
    .update()
    .await
}

async fn recover_stale_claims(now: Timestamp) -> laravel::Result<u64> {
    let stale_cutoff = now - STALE_PROCESSING_SECONDS.seconds();
    let unconfirmed = db::query!(
        "UPDATE collection_outbox
         SET status = 'nao_confirmado',
             failure_reason = 'whatsapp_nao_confirmado',
             claimed_at = NULL,
             updated_at = {now}
         WHERE status = 'processando'
           AND channel = 'whatsapp'
           AND dispatched_at IS NOT NULL
           AND claimed_at <= {stale_cutoff}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE collection_outbox
         SET status = 'pendente', claimed_at = NULL, updated_at = {now}
         WHERE status = 'processando' AND claimed_at <= {stale_cutoff}"
    )
    .update()
    .await?;
    Ok(unconfirmed)
}

async fn claim_rows(now: Timestamp, limit: i64) -> laravel::Result<Vec<ClaimedOutbox>> {
    let cutoff = now - BACKLOG_MAX_AGE_HOURS.hours();
    db::transaction(async |tx| {
        tx.query(
            "WITH claimed AS (
                SELECT o.id
                FROM collection_outbox o
                JOIN firms f ON f.id = o.firm_id
                WHERE o.status = 'pendente'
                  AND o.next_attempt_at <= $1
                  AND o.created_at >= $2
                  AND f.collection_reminders_auto_send = true
                ORDER BY o.next_attempt_at ASC, o.id ASC
                LIMIT $3
                FOR UPDATE OF o SKIP LOCKED
             )
             UPDATE collection_outbox o
             SET status = 'processando', claimed_at = $1, updated_at = $1
             FROM claimed
             WHERE o.id = claimed.id
             RETURNING o.id, o.firm_id, o.channel",
        )
        .bind(now)
        .bind(cutoff)
        .bind(limit)
        .select_as::<ClaimedOutbox>()
        .await
    })
    .await
}

#[derive(FromRow)]
struct LockedSnapshot {
    status: String,
    title_id: i64,
    contact_id: i64,
    channel: String,
    created_at: Timestamp,
    attempts: i32,
    max_attempts: i32,
    snapshot_due_on: Option<Date>,
    offset_days: i16,
    auto_send: bool,
    firm_name: String,
    firm_phone: Option<String>,
    title_status: String,
    due_on: Date,
    outstanding_cents: i64,
    linked_contact_id: Option<i64>,
    contact_type: Option<String>,
    contact_anonymized: bool,
    contact_email: Option<String>,
    contact_phone: Option<String>,
    contact_timezone: Option<String>,
}

/// Locks firm, title, and outbox row and re-verifies every pre-send invariant.
pub(super) async fn load_and_validate_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    now: Timestamp,
) -> laravel::Result<PrecheckOutcome> {
    let Some(snap) = lock_snapshot_tx(tx, claimed).await? else {
        return Ok(PrecheckOutcome::Released);
    };
    if snap.status != "processando" {
        return Ok(PrecheckOutcome::Released);
    }
    if let Some(reason) = invalidation_reason(&snap, now) {
        mark_cancelled_tx(tx, claimed.firm_id, claimed.id, reason, now).await?;
        return Ok(PrecheckOutcome::Cancelled);
    }
    if !snap.auto_send {
        release_to_pending_tx(tx, claimed.firm_id, claimed.id, now, now).await?;
        return Ok(PrecheckOutcome::Released);
    }
    let tz = effective_timezone(snap.contact_timezone.as_deref()).to_string();
    let local = local_time(now, &tz)?;
    if !is_within_send_window(&local) {
        let next_at = next_window_timestamp_tx(tx, &local, &tz).await?;
        release_to_pending_tx(tx, claimed.firm_id, claimed.id, next_at, now).await?;
        return Ok(PrecheckOutcome::Deferred);
    }
    if has_sent_today_tx(tx, claimed.firm_id, snap.title_id, &snap.channel, claimed.id, &tz, now).await? {
        mark_cancelled_tx(tx, claimed.firm_id, claimed.id, "limite_diario", now).await?;
        return Ok(PrecheckOutcome::Cancelled);
    }
    Ok(PrecheckOutcome::Ready(to_validated(claimed, snap, &tz)))
}

async fn lock_snapshot_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
) -> laravel::Result<Option<LockedSnapshot>> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE")
        .bind(claimed.firm_id)
        .select_as::<(i64,)>()
        .await?;
    let Some((title_id,)) = tx
        .query("SELECT title_id FROM collection_outbox WHERE firm_id = $1 AND id = $2")
        .bind(claimed.firm_id)
        .bind(claimed.id)
        .select_one_as::<(i64,)>()
        .await?
    else {
        return Ok(None);
    };
    tx.query("SELECT id FROM finance_titles WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(claimed.firm_id)
        .bind(title_id)
        .select_as::<(i64,)>()
        .await?;
    fetch_locked_snapshot_tx(tx, claimed.firm_id, claimed.id).await
}

async fn fetch_locked_snapshot_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
) -> laravel::Result<Option<LockedSnapshot>> {
    tx.query(
        "SELECT o.status, o.title_id, o.contact_id, o.channel, o.created_at, o.attempts, o.max_attempts,
                o.snapshot_due_on, r.offset_days, f.collection_reminders_auto_send AS auto_send,
                f.name AS firm_name, f.phone AS firm_phone, t.status AS title_status, t.due_on,
                (t.amount_cents - COALESCE((
                    SELECT SUM(s.principal_cents) FROM finance_title_settlements s
                    WHERE s.firm_id = t.firm_id AND s.title_id = t.id AND s.reversed_by_entry_id IS NULL
                ), 0))::bigint AS outstanding_cents,
                l.contact_id AS linked_contact_id, c.contact_type,
                (c.anonymized_at IS NOT NULL) AS contact_anonymized,
                c.email AS contact_email, c.phone AS contact_phone, c.timezone AS contact_timezone
         FROM collection_outbox o
         JOIN collection_reminders r ON r.firm_id = o.firm_id AND r.id = o.reminder_id
         JOIN firms f ON f.id = o.firm_id
         JOIN finance_titles t ON t.firm_id = o.firm_id AND t.id = o.title_id
         LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
         LEFT JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
         WHERE o.firm_id = $1 AND o.id = $2
         FOR UPDATE OF o",
    )
    .bind(firm_id)
    .bind(outbox_id)
    .select_one_as::<LockedSnapshot>()
    .await
}

fn invalidation_reason(snap: &LockedSnapshot, now: Timestamp) -> Option<&'static str> {
    if snap.created_at < now - BACKLOG_MAX_AGE_HOURS.hours() {
        return Some("backlog_expirado");
    }
    if snap.title_status == "quitado" || snap.outstanding_cents <= 0 {
        return Some("titulo_quitado");
    }
    if snap.title_status == "cancelado" || !matches!(snap.title_status.as_str(), "aberto" | "parcial") {
        return Some("titulo_cancelado");
    }
    if snap.snapshot_due_on.is_some_and(|saved| saved != snap.due_on) {
        return Some("vencimento_alterado");
    }
    if snap.linked_contact_id != Some(snap.contact_id)
        || snap.contact_anonymized
        || snap.contact_type.as_deref() != Some("client")
    {
        return Some("contato_removido");
    }
    None
}

fn to_validated(claimed: &ClaimedOutbox, snap: LockedSnapshot, tz: &str) -> ValidatedRow {
    ValidatedRow {
        outbox_id: claimed.id,
        firm_id: claimed.firm_id,
        title_id: snap.title_id,
        contact_id: snap.contact_id,
        offset_days: snap.offset_days,
        attempts: snap.attempts,
        max_attempts: snap.max_attempts,
        due_on: snap.due_on,
        outstanding_cents: snap.outstanding_cents,
        firm_name: snap.firm_name,
        firm_phone: snap.firm_phone,
        contact_email: snap.contact_email,
        contact_phone: snap.contact_phone,
        contact_timezone: tz.to_string(),
    }
}

pub(super) fn effective_timezone(tz: Option<&str>) -> &str {
    tz.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("America/Sao_Paulo")
}

pub(super) fn local_time(now: Timestamp, tz: &str) -> laravel::Result<laravel::time::ZonedDateTime> {
    match now.in_tz(tz) {
        Ok(zdt) => Ok(zdt),
        Err(_) => now.in_tz("America/Sao_Paulo").map_err(Into::into),
    }
}

pub(super) async fn next_window_timestamp_tx(
    tx: &mut Transaction<'_>,
    local: &laravel::time::ZonedDateTime,
    tz: &str,
) -> laravel::Result<Timestamp> {
    let (date, hour, minute) = next_window_slot(local);
    let safe_tz = if local.time_zone().iana_name().is_some() {
        tz
    } else {
        "America/Sao_Paulo"
    };
    tx.query("SELECT (($1::date + make_time($2::int, $3::int, 0)) AT TIME ZONE $4)")
        .bind(date.to_string())
        .bind(i32::from(hour))
        .bind(i32::from(minute))
        .bind(safe_tz)
        .scalar::<Timestamp>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn has_sent_today_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    channel: &str,
    exclude_id: i64,
    tz: &str,
    now: Timestamp,
) -> laravel::Result<bool> {
    let safe_tz = if now.in_tz(tz).is_ok() { tz } else { "America/Sao_Paulo" };
    let exists = tx
        .query(
            "SELECT EXISTS(
                SELECT 1
                FROM collection_outbox
                WHERE firm_id = $1
                  AND title_id = $2
                  AND channel = $3
                  AND id <> $4
                  AND (
                      status IN ('enfileirado', 'enviado', 'nao_confirmado')
                      OR (status = 'processando' AND dispatched_at IS NOT NULL)
                  )
                  AND (COALESCE(sent_at, dispatched_at, updated_at) AT TIME ZONE $5)::date
                      = ($6::timestamptz AT TIME ZONE $5)::date
            )",
        )
        .bind(firm_id)
        .bind(title_id)
        .bind(channel)
        .bind(exclude_id)
        .bind(safe_tz)
        .bind(now)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(exists)
}

pub(super) async fn mark_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'cancelado', failure_reason = $3, claimed_at = NULL, updated_at = $4
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(outbox_id)
    .bind(reason)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

pub(super) async fn mark_failed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'falhou', failure_reason = $3, claimed_at = NULL, updated_at = $4
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(outbox_id)
    .bind(reason)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

pub(super) async fn release_to_pending_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
    next_attempt_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'pendente',
             claimed_at = NULL,
             dispatched_at = NULL,
             next_attempt_at = $3,
             updated_at = $4
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(outbox_id)
    .bind(next_attempt_at)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

pub(super) fn retry_backoff_seconds(attempt: i32) -> i64 {
    match attempt {
        1 => 60,
        2 => 300,
        3 => 900,
        4 => 1800,
        _ => 3600,
    }
}
