use laravel::crypt;
use laravel::db;
use laravel::mail;
use laravel::time::{Timestamp, ToSpan};
use uuid::Uuid;

use crate::mail::OutboxPlainMail;
use crate::services::finance_collection::{self, CollectionMailGate};
use crate::services::mail_outbox::{
    CATEGORY_COLLECTION_REMINDER, CATEGORY_PORTAL_DOCUMENT_REQUEST, CATEGORY_PORTAL_NEWS,
};
use crate::services::portal;
use crate::support::lenient_encrypted::report_unreadable;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryReport {
    pub claimed: u64,
    pub sent: u64,
    pub retried: u64,
    pub failed: u64,
}

#[derive(Clone, Debug, db::FromRow)]
pub struct ClaimedRow {
    pub id: i64,
    pub firm_id: i64,
    pub category: String,
    pub claim_token: String,
    recipient_email_encrypted: String,
    subject_encrypted: String,
    body_encrypted: String,
    attempts: i32,
    max_attempts: i32,
}

/// Atomically claims up to `limit` pending/retryable outbox rows with a unique `claim_token`
/// and delivers each row in isolation so one failing row never aborts the batch.
pub async fn deliver_batch(limit: i64) -> laravel::Result<DeliveryReport> {
    let now = laravel::now().timestamp();
    let rows = claim_rows(now, limit).await?;
    let mut report = DeliveryReport {
        claimed: rows.len() as u64,
        ..DeliveryReport::default()
    };

    for row in &rows {
        if deliver_one(row, &mut report).await.is_err() {
            tracing::warn!(
                firm_id = row.firm_id,
                mail_outbox_id = row.id,
                category = %row.category,
                "mail outbox row processing failed"
            );
            handle_row_error(row, &mut report).await;
        }
    }

    Ok(report)
}

const STALE_PROCESSING_SECONDS: i64 = 600;

pub async fn claim_rows(now: Timestamp, limit: i64) -> laravel::Result<Vec<ClaimedRow>> {
    let stale_cutoff = now - STALE_PROCESSING_SECONDS.seconds();
    let token = Uuid::new_v4().to_string();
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
             SET status = 'processing', claim_token = $4, updated_at = $1
             FROM claimed
             WHERE m.id = claimed.id
             RETURNING m.id, m.firm_id, m.category, m.claim_token,
                       m.recipient_email_encrypted, m.subject_encrypted,
                       m.body_encrypted, m.attempts, m.max_attempts",
        )
        .bind(now)
        .bind(stale_cutoff)
        .bind(limit)
        .bind(&token)
        .select_as::<ClaimedRow>()
        .await
    })
    .await
}

pub async fn deliver_one(row: &ClaimedRow, report: &mut DeliveryReport) -> laravel::Result<()> {
    let email = opened(row.id, &row.recipient_email_encrypted)?;
    let subject = opened(row.id, &row.subject_encrypted)?;
    let body = opened(row.id, &row.body_encrypted)?;
    if row.category == CATEGORY_COLLECTION_REMINDER && !check_collection_gate(row, &email).await? {
        return Ok(());
    }
    let is_notice = [CATEGORY_PORTAL_NEWS, CATEGORY_PORTAL_DOCUMENT_REQUEST].contains(&row.category.as_str());
    if is_notice && !portal::notice_may_leave(row.firm_id, row.id, &row.category).await? {
        return Ok(());
    }
    if !confirm_mail_claim(row).await? {
        return Ok(());
    }
    let mailable = OutboxPlainMail { subject, body };
    match mail::to(email).send(mailable).await {
        Ok(_) if mark_sent(row).await? => report.sent += 1,
        Ok(_) => {}
        Err(_) => apply_failure_report(
            record_failure(row, "Falha ao entregar e-mail pelo provedor.").await?,
            report,
        ),
    }
    Ok(())
}

/// A row that no key opens is tried again like any other failure, and the rows after it still leave (#519).
fn opened(id: i64, stored: &str) -> laravel::Result<String> {
    crypt::decrypt_string(stored).inspect_err(|_| report_unreadable("mail_outbox", id))
}

async fn handle_row_error(row: &ClaimedRow, report: &mut DeliveryReport) {
    if let Ok(outcome) = record_failure(row, "Falha interna ao processar e-mail.").await {
        apply_failure_report(outcome, report);
    }
}

fn apply_failure_report((updated, exhausted): (bool, bool), report: &mut DeliveryReport) {
    if !updated {
        return;
    }
    if exhausted {
        report.failed += 1;
    } else {
        report.retried += 1;
    }
}

async fn confirm_mail_claim(row: &ClaimedRow) -> laravel::Result<bool> {
    let owned = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM mail_outbox
            WHERE firm_id = {row.firm_id} AND id = {row.id}
              AND status = 'processing' AND claim_token = {row.claim_token}
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(owned)
}

async fn check_collection_gate(row: &ClaimedRow, recipient: &str) -> laravel::Result<bool> {
    match finance_collection::verify_collection_mail_for_delivery(row.firm_id, row.id, &row.claim_token, recipient)
        .await?
    {
        CollectionMailGate::Proceed => Ok(true),
        CollectionMailGate::Cancelled => Ok(false),
        CollectionMailGate::DeferUntil(next_attempt_at) => {
            let now = laravel::now().timestamp();
            db::query!(
                "UPDATE mail_outbox
                 SET status = 'pending', claim_token = NULL, next_attempt_at = {next_attempt_at}, updated_at = {now}
                 WHERE firm_id = {row.firm_id} AND id = {row.id}
                   AND status = 'processing' AND claim_token = {row.claim_token}"
            )
            .update()
            .await?;
            Ok(false)
        }
    }
}

/// Locks `collection_outbox` first (preserving `collection_outbox` -> `mail_outbox` lock order), then
/// marks `mail_outbox` and `collection_outbox` sent in one transaction. E-mail delivery is at-least-once:
/// a crash after provider acceptance and before commit may resend once.
async fn mark_sent(row: &ClaimedRow) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        if row.category == CATEGORY_COLLECTION_REMINDER {
            lock_collection_outbox_tx(tx, row.firm_id, row.id).await?;
        }
        let updated = tx
            .query(
                "UPDATE mail_outbox
                 SET status = 'sent', sent_at = $4, attempts = attempts + 1,
                     last_error = NULL, claim_token = NULL, updated_at = $4
                 WHERE firm_id = $1 AND id = $2 AND status = 'processing' AND claim_token = $3",
            )
            .bind(row.firm_id)
            .bind(row.id)
            .bind(&row.claim_token)
            .bind(now)
            .update()
            .await?;
        if updated == 0 {
            tracing::warn!(
                firm_id = row.firm_id,
                mail_outbox_id = row.id,
                "mail outbox row claim lost before recording sent"
            );
            return Ok(false);
        }
        if row.category == CATEGORY_COLLECTION_REMINDER {
            finance_collection::mark_email_outbox_sent_tx(tx, row.firm_id, row.id, now).await?;
        }
        Ok(true)
    })
    .await
}

async fn record_failure(row: &ClaimedRow, sanitized_error: &str) -> laravel::Result<(bool, bool)> {
    let now = laravel::now().timestamp();
    let next_attempts = row.attempts + 1;
    let exhausted = next_attempts >= row.max_attempts;
    let status = if exhausted { "failed" } else { "pending" };
    let next_attempt_at = now + backoff_seconds(next_attempts).seconds();

    db::transaction(async |tx| {
        if exhausted && row.category == CATEGORY_COLLECTION_REMINDER {
            lock_collection_outbox_tx(tx, row.firm_id, row.id).await?;
        }
        let updated = tx
            .query(
                "UPDATE mail_outbox
                 SET status = $4, attempts = $5, next_attempt_at = $6,
                     last_error = $7, claim_token = NULL, updated_at = $8
                 WHERE firm_id = $1 AND id = $2 AND status = 'processing' AND claim_token = $3",
            )
            .bind(row.firm_id)
            .bind(row.id)
            .bind(&row.claim_token)
            .bind(status)
            .bind(next_attempts)
            .bind(next_attempt_at)
            .bind(sanitized_error)
            .bind(now)
            .update()
            .await?;
        if updated > 0 && exhausted && row.category == CATEGORY_COLLECTION_REMINDER {
            finance_collection::mark_email_outbox_failed_tx(tx, row.firm_id, row.id, now).await?;
        }
        Ok((updated > 0, exhausted))
    })
    .await
}

async fn lock_collection_outbox_tx(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM collection_outbox WHERE firm_id = $1 AND mail_outbox_id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(mail_outbox_id)
        .select_as::<(i64,)>()
        .await?;
    Ok(())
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
