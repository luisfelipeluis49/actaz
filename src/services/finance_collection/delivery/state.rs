//! Claim-guarded `collection_outbox` state transitions and per-row error isolation (#437).

use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use super::{ClaimedOutbox, CollectionDeliveryReport};

/// True when the same firm, title, channel, offset, and due date already has a reminder that was sent,
/// enqueued, left unconfirmed, or started dispatch (`dispatched_at IS NOT NULL`).
pub(in crate::services::finance_collection) async fn has_existing_delivery_for_offset_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    channel: &str,
    offset_days: i16,
    due_on: Date,
    exclude_outbox_id: Option<i64>,
) -> laravel::Result<bool> {
    let exists = tx
        .query(
            "SELECT EXISTS(
                SELECT 1
                FROM collection_outbox o
                JOIN collection_reminders r ON r.firm_id = o.firm_id AND r.id = o.reminder_id
                WHERE o.firm_id = $1
                  AND o.title_id = $2
                  AND o.channel = $3
                  AND r.offset_days = $4
                  AND o.snapshot_due_on = $5
                  AND ($6::bigint IS NULL OR o.id <> $6)
                  AND (o.status IN ('enviado', 'enfileirado', 'nao_confirmado') OR o.dispatched_at IS NOT NULL)
            )",
        )
        .bind(firm_id)
        .bind(title_id)
        .bind(channel)
        .bind(offset_days)
        .bind(due_on)
        .bind(exclude_outbox_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(exists)
}

enum RowErrorOutcome {
    Retried,
    Failed,
    Unconfirmed,
    Ignored,
}

#[derive(FromRow)]
struct ErrorRowState {
    attempts: i32,
    max_attempts: i32,
    dispatched_at: Option<Timestamp>,
}

/// Records an unexpected per-row error with bounded retries (or `nao_confirmado` if WhatsApp already left).
pub(super) async fn handle_row_error(row: &ClaimedOutbox, now: Timestamp, report: &mut CollectionDeliveryReport) {
    let res = db::transaction(async |tx| record_row_error_tx(tx, row, now).await).await;
    match res {
        Ok(RowErrorOutcome::Retried) => report.retried += 1,
        Ok(RowErrorOutcome::Failed) => report.failed += 1,
        Ok(RowErrorOutcome::Unconfirmed) => report.unconfirmed += 1,
        Ok(RowErrorOutcome::Ignored) | Err(_) => {}
    }
}

async fn record_row_error_tx(
    tx: &mut Transaction<'_>,
    row: &ClaimedOutbox,
    now: Timestamp,
) -> laravel::Result<RowErrorOutcome> {
    let Some(state) = tx
        .query(
            "SELECT attempts, max_attempts, dispatched_at
             FROM collection_outbox
             WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3
             FOR UPDATE",
        )
        .bind(row.firm_id)
        .bind(row.id)
        .bind(&row.claim_token)
        .select_one_as::<ErrorRowState>()
        .await?
    else {
        return Ok(RowErrorOutcome::Ignored);
    };
    if row.channel == "whatsapp" && state.dispatched_at.is_some() {
        mark_unconfirmed_claimed_tx(tx, row, now).await?;
        return Ok(RowErrorOutcome::Unconfirmed);
    }
    let next_attempts = state.attempts + 1;
    if next_attempts >= state.max_attempts {
        mark_failed_with_attempt_tx(tx, row, next_attempts, "tentativas_esgotadas", now).await?;
        return Ok(RowErrorOutcome::Failed);
    }
    let next_at = now + retry_backoff_seconds(next_attempts).seconds();
    release_with_attempt_tx(tx, row, next_attempts, next_at, now).await?;
    Ok(RowErrorOutcome::Retried)
}

pub(super) async fn mark_cancelled_claimed_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'cancelado', failure_reason = $4, claimed_at = NULL, claim_token = NULL, updated_at = $5
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(claimed.firm_id)
    .bind(claimed.id)
    .bind(&claimed.claim_token)
    .bind(reason)
    .bind(now)
    .update()
    .await
}

pub(super) async fn mark_failed_claimed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
    claim_token: &str,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'falhou', failure_reason = $4, claimed_at = NULL, claim_token = NULL, updated_at = $5
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(firm_id)
    .bind(outbox_id)
    .bind(claim_token)
    .bind(reason)
    .bind(now)
    .update()
    .await
}

async fn mark_failed_with_attempt_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    attempts: i32,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'falhou', attempts = $4, failure_reason = $5,
             claimed_at = NULL, claim_token = NULL, updated_at = $6
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(claimed.firm_id)
    .bind(claimed.id)
    .bind(&claimed.claim_token)
    .bind(attempts)
    .bind(reason)
    .bind(now)
    .update()
    .await
}

async fn mark_unconfirmed_claimed_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'nao_confirmado', failure_reason = 'whatsapp_nao_confirmado',
             claimed_at = NULL, claim_token = NULL, updated_at = $4
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(claimed.firm_id)
    .bind(claimed.id)
    .bind(&claimed.claim_token)
    .bind(now)
    .update()
    .await
}

pub(super) async fn release_to_pending_claimed_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    next_attempt_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'pendente', claimed_at = NULL, claim_token = NULL,
             dispatched_at = NULL, next_attempt_at = $4, updated_at = $5
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(claimed.firm_id)
    .bind(claimed.id)
    .bind(&claimed.claim_token)
    .bind(next_attempt_at)
    .bind(now)
    .update()
    .await
}

async fn release_with_attempt_tx(
    tx: &mut Transaction<'_>,
    claimed: &ClaimedOutbox,
    attempts: i32,
    next_attempt_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'pendente', attempts = $4, claimed_at = NULL, claim_token = NULL,
             dispatched_at = NULL, next_attempt_at = $5, updated_at = $6
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(claimed.firm_id)
    .bind(claimed.id)
    .bind(&claimed.claim_token)
    .bind(attempts)
    .bind(next_attempt_at)
    .bind(now)
    .update()
    .await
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
