//! Delivery worker for `collection_outbox` (#437, ADR 0040, ADR 0057).

mod cancel;
mod email;
mod state;
mod whatsapp;

pub use cancel::{
    cancel_closed_titles_outbox, cancel_contact_outbox_on_erasure, cancel_contact_outbox_on_merge_tx,
    cancel_title_outbox_tx,
};
pub use email::{
    CollectionMailGate, mark_email_outbox_failed_tx, mark_email_outbox_sent_tx, verify_collection_mail_for_delivery,
};
pub(super) use state::has_existing_delivery_for_offset_tx;
use state::{
    handle_row_error, mark_cancelled_claimed_tx, mark_failed_claimed_tx, release_to_pending_claimed_tx,
    retry_backoff_seconds,
};

use std::sync::Arc;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use uuid::Uuid;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::services::whatsapp::WhatsappTransport;

use super::window::{
    BACKLOG_MAX_AGE_HOURS, effective_timezone, is_backlog_expired, is_within_send_window, local_time,
    next_window_timestamp,
};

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

#[derive(Clone, Debug, FromRow)]
pub struct ClaimedOutbox {
    pub id: i64,
    pub firm_id: i64,
    pub channel: String,
    pub claim_token: String,
}

pub(super) struct ValidatedRow {
    pub outbox_id: i64,
    pub firm_id: i64,
    pub title_id: i64,
    pub contact_id: i64,
    pub claim_token: String,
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
    pub contributions_not_calculated: bool,
}

pub(super) enum PrecheckOutcome {
    Ready(ValidatedRow),
    Deferred,
    Cancelled,
    Released,
}

/// Expires stale backlog rows, recovers crashed claims, and claims/processes one row at a time with fresh `now`.
pub async fn deliver_batch(
    limit: i64,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Arc<dyn WhatsappTransport>,
) -> laravel::Result<CollectionDeliveryReport> {
    let start_now = laravel::now().timestamp();
    let expired = expire_old_backlog(start_now).await?;
    let unconfirmed_recovered = recover_stale_claims(start_now).await?;
    let mut report = CollectionDeliveryReport {
        expired,
        unconfirmed: unconfirmed_recovered,
        ..CollectionDeliveryReport::default()
    };
    for _ in 0..limit.max(0) {
        let now = laravel::now().timestamp();
        let Some(row) = claim_next_row(now).await? else {
            break;
        };
        report.claimed += 1;
        process_claimed_row(&row, now, whatsapp_config, Arc::clone(&whatsapp_transport), &mut report).await;
    }
    Ok(report)
}

/// Claims a single pending due row atomically with a unique `claim_token`.
pub async fn claim_next_row(now: Timestamp) -> laravel::Result<Option<ClaimedOutbox>> {
    let token = Uuid::new_v4().to_string();
    db::transaction(async |tx| {
        tx.query(
            "WITH claimed AS (
                SELECT o.id
                FROM collection_outbox o
                JOIN firms f ON f.id = o.firm_id
                WHERE o.status = 'pendente'
                  AND o.next_attempt_at <= $1
                  AND f.collection_reminders_auto_send = true
                ORDER BY o.next_attempt_at ASC, o.id ASC
                LIMIT 1
                FOR UPDATE OF o SKIP LOCKED
             )
             UPDATE collection_outbox o
             SET status = 'processando',
                 claimed_at = $1,
                 claim_token = $2,
                 dispatched_at = NULL,
                 updated_at = $1
             FROM claimed
             WHERE o.id = claimed.id
             RETURNING o.id, o.firm_id, o.channel, o.claim_token",
        )
        .bind(now)
        .bind(&token)
        .select_one_as::<ClaimedOutbox>()
        .await
    })
    .await
}

/// Processes one claimed row; isolates unexpected errors so a bad row never blocks other firms.
pub async fn process_claimed_row(
    row: &ClaimedOutbox,
    now: Timestamp,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Arc<dyn WhatsappTransport>,
    report: &mut CollectionDeliveryReport,
) {
    let outcome = match row.channel.as_str() {
        "email" => email::process_claimed(row, now, report).await,
        "whatsapp" => whatsapp::process_claimed(row, now, whatsapp_config, whatsapp_transport, report).await,
        _ => Ok(()),
    };
    if outcome.is_err() {
        tracing::warn!(
            firm_id = row.firm_id,
            outbox_id = row.id,
            channel = %row.channel,
            "collection outbox row processing failed"
        );
        handle_row_error(row, now, report).await;
    }
}

#[derive(FromRow)]
struct BacklogCandidate {
    id: i64,
    firm_id: i64,
    scheduled_at: Timestamp,
    reminder_timezone: String,
    contact_timezone: Option<String>,
}

async fn expire_old_backlog(now: Timestamp) -> laravel::Result<u64> {
    let prefilter = now - BACKLOG_MAX_AGE_HOURS.hours();
    let candidates = db::query!(
        "SELECT o.id, o.firm_id, r.scheduled_at, r.timezone AS reminder_timezone, c.timezone AS contact_timezone
         FROM collection_outbox o
         JOIN collection_reminders r ON r.firm_id = o.firm_id AND r.id = o.reminder_id
         LEFT JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
         WHERE o.status = 'pendente' AND r.scheduled_at < {prefilter}
         ORDER BY r.scheduled_at ASC, o.id ASC
         LIMIT 500"
    )
    .select_as::<BacklogCandidate>()
    .await?;
    let mut expired = 0_u64;
    for candidate in candidates {
        let tz = effective_timezone(
            candidate
                .contact_timezone
                .as_deref()
                .or(Some(&candidate.reminder_timezone)),
        );
        if !is_backlog_expired(candidate.scheduled_at, tz, now)? {
            continue;
        }
        let updated = db::query!(
            "UPDATE collection_outbox
             SET status = 'cancelado',
                 failure_reason = 'backlog_expirado',
                 claimed_at = NULL,
                 claim_token = NULL,
                 updated_at = {now}
             WHERE firm_id = {candidate.firm_id} AND id = {candidate.id} AND status = 'pendente'"
        )
        .update()
        .await?;
        expired += updated;
    }
    Ok(expired)
}

async fn recover_stale_claims(now: Timestamp) -> laravel::Result<u64> {
    let stale_cutoff = now - STALE_PROCESSING_SECONDS.seconds();
    db::transaction(async |tx| {
        let unconfirmed = tx
            .query(
                "UPDATE collection_outbox
                 SET status = 'nao_confirmado',
                     failure_reason = 'whatsapp_nao_confirmado',
                     claimed_at = NULL,
                     claim_token = NULL,
                     updated_at = $1
                 WHERE status = 'processando'
                   AND channel = 'whatsapp'
                   AND dispatched_at IS NOT NULL
                   AND claimed_at <= $2",
            )
            .bind(now)
            .bind(stale_cutoff)
            .update()
            .await?;
        tx.query(
            "UPDATE collection_outbox
             SET status = 'pendente', claimed_at = NULL, claim_token = NULL, updated_at = $1
             WHERE status = 'processando'
               AND claimed_at <= $2
               AND (channel <> 'whatsapp' OR dispatched_at IS NULL)",
        )
        .bind(now)
        .bind(stale_cutoff)
        .update()
        .await?;
        Ok(unconfirmed)
    })
    .await
}

#[derive(FromRow)]
struct LockedSnapshot {
    status: String,
    claim_token: Option<String>,
    dispatched_at: Option<Timestamp>,
    title_id: i64,
    contact_id: i64,
    channel: String,
    attempts: i32,
    max_attempts: i32,
    snapshot_due_on: Option<Date>,
    offset_days: i16,
    scheduled_at: Timestamp,
    reminder_active: bool,
    reminder_timezone: String,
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
    contributions_not_calculated: bool,
}

/// Locks firm, title, and outbox row and re-verifies claim ownership and every pre-send invariant.
pub(super) async fn load_and_validate_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    now: Timestamp,
) -> laravel::Result<PrecheckOutcome> {
    let Some(snap) = lock_snapshot_tx(tx, claimed).await? else {
        return Ok(PrecheckOutcome::Released);
    };
    if snap.status != "processando"
        || snap.claim_token.as_deref() != Some(claimed.claim_token.as_str())
        || snap.dispatched_at.is_some()
    {
        return Ok(PrecheckOutcome::Released);
    }
    let tz = effective_timezone(snap.contact_timezone.as_deref().or(Some(&snap.reminder_timezone))).to_string();
    if let Some(reason) = invalidation_reason(&snap, &tz, now)? {
        mark_cancelled_claimed_tx(tx, claimed, reason, now).await?;
        return Ok(PrecheckOutcome::Cancelled);
    }
    if !snap.auto_send {
        release_to_pending_claimed_tx(tx, claimed, now, now).await?;
        return Ok(PrecheckOutcome::Released);
    }
    let local = local_time(now, &tz)?;
    if !is_within_send_window(&local) {
        let next_at = next_window_timestamp(&local, &tz)?;
        release_to_pending_claimed_tx(tx, claimed, next_at, now).await?;
        return Ok(PrecheckOutcome::Deferred);
    }
    if let Some(reason) = duplicate_or_cap_reason_tx(tx, claimed, &snap, &tz, now).await? {
        mark_cancelled_claimed_tx(tx, claimed, reason, now).await?;
        return Ok(PrecheckOutcome::Cancelled);
    }
    Ok(PrecheckOutcome::Ready(to_validated(claimed, snap, &tz)))
}

async fn duplicate_or_cap_reason_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    snap: &LockedSnapshot,
    tz: &str,
    now: Timestamp,
) -> laravel::Result<Option<&'static str>> {
    if has_existing_delivery_for_offset_tx(
        tx,
        claimed.firm_id,
        snap.title_id,
        &snap.channel,
        snap.offset_days,
        snap.due_on,
        Some(claimed.id),
    )
    .await?
    {
        return Ok(Some("ja_enviado"));
    }
    if has_sent_today_tx(tx, claimed.firm_id, snap.title_id, &snap.channel, claimed.id, tz, now).await? {
        return Ok(Some("limite_diario"));
    }
    Ok(None)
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
        "SELECT o.status, o.claim_token, o.dispatched_at, o.title_id, o.contact_id, o.channel,
                o.attempts, o.max_attempts, o.snapshot_due_on,
                r.offset_days, r.scheduled_at, r.active AS reminder_active, r.timezone AS reminder_timezone,
                f.collection_reminders_auto_send AS auto_send, f.name AS firm_name, f.phone AS firm_phone,
                t.status AS title_status, t.due_on,
                (t.amount_cents - COALESCE((
                    SELECT SUM(s.principal_cents) FROM finance_title_settlements s
                    WHERE s.firm_id = t.firm_id AND s.title_id = t.id AND s.reversed_by_entry_id IS NULL
                ), 0))::bigint AS outstanding_cents,
                l.contact_id AS linked_contact_id, c.contact_type,
                (c.anonymized_at IS NOT NULL) AS contact_anonymized,
                c.email AS contact_email, c.phone AS contact_phone, c.timezone AS contact_timezone,
                EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL) AS contributions_not_calculated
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

fn invalidation_reason(snap: &LockedSnapshot, tz: &str, now: Timestamp) -> laravel::Result<Option<&'static str>> {
    if snap.title_status == "quitado" || snap.outstanding_cents <= 0 {
        return Ok(Some("titulo_quitado"));
    }
    if snap.title_status == "cancelado" || !matches!(snap.title_status.as_str(), "aberto" | "parcial") {
        return Ok(Some("titulo_cancelado"));
    }
    if !snap.reminder_active {
        return Ok(Some("agenda_substituida"));
    }
    if is_backlog_expired(snap.scheduled_at, tz, now)? {
        return Ok(Some("backlog_expirado"));
    }
    if snap.snapshot_due_on.is_some_and(|saved| saved != snap.due_on) {
        return Ok(Some("vencimento_alterado"));
    }
    if snap.linked_contact_id != Some(snap.contact_id)
        || snap.contact_anonymized
        || snap.contact_type.as_deref() != Some("client")
    {
        return Ok(Some("contato_removido"));
    }
    Ok(None)
}

fn to_validated(claimed: &ClaimedOutbox, snap: LockedSnapshot, tz: &str) -> ValidatedRow {
    ValidatedRow {
        outbox_id: claimed.id,
        firm_id: claimed.firm_id,
        title_id: snap.title_id,
        contact_id: snap.contact_id,
        claim_token: claimed.claim_token.clone(),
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
        contributions_not_calculated: snap.contributions_not_calculated,
    }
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
                WHERE firm_id = $1 AND title_id = $2 AND channel = $3 AND id <> $4
                  AND (status IN ('enfileirado', 'enviado', 'nao_confirmado')
                       OR (status = 'processando' AND dispatched_at IS NOT NULL))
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
