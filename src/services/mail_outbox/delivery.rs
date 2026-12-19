use laravel::crypt::Encrypted;
use laravel::db;
use laravel::mail;
use laravel::time::{Timestamp, ToSpan};

use crate::mail::OutboxPlainMail;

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
             RETURNING m.id, m.firm_id, m.recipient_email_encrypted, m.subject_encrypted,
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
    let email = row.recipient_email_encrypted.as_str().to_owned();
    let mailable = OutboxPlainMail {
        subject: row.subject_encrypted.as_str().to_owned(),
        body: row.body_encrypted.as_str().to_owned(),
    };

    match mail::to(email).send(mailable).await {
        Ok(_) => {
            mark_sent(row.firm_id, row.id).await?;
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

async fn mark_sent(firm_id: i64, id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE mail_outbox
         SET status = 'sent', sent_at = {now}, attempts = attempts + 1, last_error = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn record_failure(row: &ClaimedRow, sanitized_error: &str) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let next_attempts = row.attempts + 1;
    let exhausted = next_attempts >= row.max_attempts;
    let status = if exhausted { "failed" } else { "pending" };
    let next_attempt_at = now + backoff_seconds(next_attempts).seconds();

    db::query!(
        "UPDATE mail_outbox
         SET status = {status}, attempts = {next_attempts}, next_attempt_at = {next_attempt_at},
             last_error = {sanitized_error}, updated_at = {now}
         WHERE firm_id = {row.firm_id} AND id = {row.id}"
    )
    .update()
    .await?;

    Ok(exhausted)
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
