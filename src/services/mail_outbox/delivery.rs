use laravel::crypt::Encrypted;
use laravel::db;
use laravel::mail;
use laravel::time::{Timestamp, ToSpan};

use crate::mail::OutboxPlainMail;
use crate::services::finance_collection::{self, CollectionMailGate};
use crate::services::mail_outbox::CATEGORY_COLLECTION_REMINDER;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryReport {
    pub claimed: u64,
    pub sent: u64,
    pub retried: u64,
    pub failed: u64,
}

#[derive(db::FromRow)]
struct ClaimedRow {
    id: i64,
    firm_id: i64,
    category: String,
    recipient_email_encrypted: Encrypted<String>,
    subject_encrypted: Encrypted<String>,
    body_encrypted: Encrypted<String>,
    attempts: i32,
    max_attempts: i32,
}

/// Atomically claims up to `limit` pending/retryable outbox rows and delivers them via `laravel::mail`.
pub async fn deliver_batch(limit: i64) -> laravel::Result<DeliveryReport> {
    let now = laravel::now().timestamp();
    let rows = claim_rows(now, limit).await?;
    let mut report = DeliveryReport {
        claimed: rows.len() as u64,
        ..DeliveryReport::default()
    };

    for row in rows {
        deliver_one(row, &mut report).await?;
    }

    Ok(report)
}

const STALE_PROCESSING_SECONDS: i64 = 600;

async fn claim_rows(now: Timestamp, limit: i64) -> laravel::Result<Vec<ClaimedRow>> {
    let stale_cutoff = now - STALE_PROCESSING_SECONDS.seconds();
    db::transaction(async |tx| {
        tx.query(
            "WITH claimed AS (
                SELECT id FROM mail_outbox
                WHERE (status = 'pending' AND next_attempt_at <= $1)
                   OR (status = 'processing' AND updated_at <= $2)
                ORDER BY next_attempt_at ASC, id ASC
                LIMIT $3
                FOR UPDATE SKIP LOCKED
             )
             UPDATE mail_outbox m
             SET status = 'processing', updated_at = $1
             FROM claimed
             WHERE m.id = claimed.id
             RETURNING m.id, m.firm_id, m.category, m.recipient_email_encrypted, m.subject_encrypted,
                       m.body_encrypted, m.attempts, m.max_attempts",
        )
        .bind(now)
        .bind(stale_cutoff)
        .bind(limit)
        .select_as::<ClaimedRow>()
        .await
    })
    .await
}

async fn deliver_one(row: ClaimedRow, report: &mut DeliveryReport) -> laravel::Result<()> {
    if row.category == CATEGORY_COLLECTION_REMINDER && !check_collection_gate(&row).await? {
        return Ok(());
    }
    let email = row.recipient_email_encrypted.as_str().to_owned();
    let mailable = OutboxPlainMail {
        subject: row.subject_encrypted.as_str().to_owned(),
        body: row.body_encrypted.as_str().to_owned(),
    };

    match mail::to(email).send(mailable).await {
        Ok(_) => {
            mark_sent(&row).await?;
            report.sent += 1;
        }
        Err(_) => {
            let exhausted = record_failure(&row, "Falha ao entregar e-mail pelo provedor.").await?;
            if exhausted {
                report.failed += 1;
            } else {
                report.retried += 1;
            }
        }
    }

    Ok(())
}

async fn check_collection_gate(row: &ClaimedRow) -> laravel::Result<bool> {
    let recipient = row.recipient_email_encrypted.as_str();
    match finance_collection::verify_collection_mail_for_delivery(row.firm_id, row.id, recipient).await? {
        CollectionMailGate::Proceed => Ok(true),
        CollectionMailGate::Cancelled => Ok(false),
        CollectionMailGate::DeferUntil(next_attempt_at) => {
            let now = laravel::now().timestamp();
            db::query!(
                "UPDATE mail_outbox
                 SET status = 'pending', next_attempt_at = {next_attempt_at}, updated_at = {now}
                 WHERE firm_id = {row.firm_id} AND id = {row.id} AND status = 'processing'"
            )
            .update()
            .await?;
            Ok(false)
        }
    }
}

/// Marks `collection_outbox` and `mail_outbox` as sent in one transaction (preserving lock order
/// `collection_outbox` -> `mail_outbox`). E-mail delivery is at-least-once: a crash after provider
/// acceptance and before commit may resend once.
async fn mark_sent(row: &ClaimedRow) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        if row.category == CATEGORY_COLLECTION_REMINDER {
            finance_collection::mark_email_outbox_sent_tx(tx, row.firm_id, row.id, now).await?;
        }
        tx.query(
            "UPDATE mail_outbox
             SET status = 'sent', sent_at = $3, attempts = attempts + 1, last_error = NULL, updated_at = $3
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(row.firm_id)
        .bind(row.id)
        .bind(now)
        .update()
        .await?;
        Ok(())
    })
    .await
}

async fn record_failure(row: &ClaimedRow, sanitized_error: &str) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let next_attempts = row.attempts + 1;
    let exhausted = next_attempts >= row.max_attempts;
    let status = if exhausted { "failed" } else { "pending" };
    let next_attempt_at = now + backoff_seconds(next_attempts).seconds();

    db::transaction(async |tx| {
        if exhausted && row.category == CATEGORY_COLLECTION_REMINDER {
            finance_collection::mark_email_outbox_failed_tx(tx, row.firm_id, row.id, now).await?;
        }
        tx.query(
            "UPDATE mail_outbox
             SET status = $3, attempts = $4, next_attempt_at = $5, last_error = $6, updated_at = $7
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(row.firm_id)
        .bind(row.id)
        .bind(status)
        .bind(next_attempts)
        .bind(next_attempt_at)
        .bind(sanitized_error)
        .bind(now)
        .update()
        .await?;
        Ok(exhausted)
    })
    .await
}

fn backoff_seconds(attempt: i32) -> i64 {
    match attempt {
        1 => 60,
        2 => 300,
        3 => 900,
        4 => 1800,
        _ => 3600,
    }
}
