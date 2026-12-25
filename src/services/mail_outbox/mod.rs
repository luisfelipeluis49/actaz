//! Durable, encrypted e-mail outbox (#101), reusable by #176 (portal) and #222 (scheduled reports).

mod clients;
mod delivery;
mod job;
mod rotation;

pub use clients::{
    CLIENT_MAIL_INTERVAL_MINUTES, cancel_for_contact, cancel_one, contact_of, enqueue_for_contact, erase_for_contact,
    lock_contact, recent_for_contact,
};
pub use delivery::{ClaimedRow, DeliveryReport, claim_rows, deliver_batch, deliver_one};
pub use job::DeliverMailOutbox;
pub use rotation::rotate_encrypted_fields;

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde::Serialize;

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_PROCESSING: &str = "processing";
pub const STATUS_SENT: &str = "sent";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_CANCELLED: &str = "cancelled";

pub const CATEGORY_NOTIFICATION: &str = "notification";
pub const CATEGORY_NOTIFICATION_DIGEST: &str = "notification_digest";
pub const CATEGORY_PORTAL_LOGIN: &str = "portal_login";
pub const CATEGORY_PORTAL_INVITATION: &str = "portal_invitation";
pub const CATEGORY_PORTAL_DOCUMENT_REQUEST: &str = "portal_document_request";
/// Something was released to the client in the portal.
pub const CATEGORY_PORTAL_NEWS: &str = "portal_news";
pub const CATEGORY_SCHEDULED_REPORT: &str = "scheduled_report";
pub const CATEGORY_COLLECTION_REMINDER: &str = "collection_reminder";
/// Carries the link that sets a new password. `password_recovery::sweep_expired` deletes these rows after a day.
pub const CATEGORY_PASSWORD_RESET: &str = "password_reset";
pub const CATEGORY_PASSWORD_CHANGED: &str = "password_changed";
pub const CATEGORY_TWO_FACTOR_RESET: &str = "two_factor_reset";

pub const DEFAULT_MAX_ATTEMPTS: i32 = 5;

pub struct NewOutboxMail {
    pub firm_id: i64,
    pub recipient_user_id: Option<i64>,
    pub recipient_email: String,
    pub subject: String,
    pub text_body: String,
    pub category: String,
    pub dedupe_key: Option<String>,
}

struct EncryptedPayload {
    email: String,
    subject: String,
    body: String,
}

#[derive(db::FromRow, Serialize)]
pub struct OutboxFailureRow {
    pub id: i64,
    pub category: String,
    pub status: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub last_error: Option<String>,
    pub updated_at: Timestamp,
}

fn encrypt_payload(mail: &NewOutboxMail) -> laravel::Result<EncryptedPayload> {
    Ok(EncryptedPayload {
        email: crypt::encrypt_string(mail.recipient_email.trim())?,
        subject: crypt::encrypt_string(&mail.subject)?,
        body: crypt::encrypt_string(&mail.text_body)?,
    })
}

/// Inserts an encrypted e-mail into `mail_outbox`. Returns `None` if deduplicated by `(firm_id, dedupe_key)`.
pub async fn enqueue(mail: NewOutboxMail) -> laravel::Result<Option<i64>> {
    let encrypted = encrypt_payload(&mail)?;
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO mail_outbox (
            firm_id, recipient_user_id, recipient_email_encrypted, subject_encrypted, body_encrypted,
            category, dedupe_key, status, attempts, max_attempts, next_attempt_at, created_at, updated_at
        )
        VALUES (
            {mail.firm_id}, {mail.recipient_user_id}, {encrypted.email}, {encrypted.subject}, {encrypted.body},
            {mail.category}, {mail.dedupe_key}, 'pending', 0, {DEFAULT_MAX_ATTEMPTS}, {now}, {now}, {now}
        )
        ON CONFLICT (firm_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING
        RETURNING id"
    )
    .scalar::<i64>()
    .await
}

/// Transaction-scoped variant of [`enqueue`] for atomic outbox writes alongside domain state changes.
pub async fn enqueue_in_tx(tx: &mut Transaction<'_>, mail: NewOutboxMail) -> laravel::Result<Option<i64>> {
    let encrypted = encrypt_payload(&mail)?;
    let now = laravel::now().timestamp();
    tx.query(
        "INSERT INTO mail_outbox (
            firm_id, recipient_user_id, recipient_email_encrypted, subject_encrypted, body_encrypted,
            category, dedupe_key, status, attempts, max_attempts, next_attempt_at, created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', 0, $8, $9, $9, $9)
        ON CONFLICT (firm_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING
        RETURNING id",
    )
    .bind(mail.firm_id)
    .bind(mail.recipient_user_id)
    .bind(encrypted.email)
    .bind(encrypted.subject)
    .bind(encrypted.body)
    .bind(mail.category)
    .bind(mail.dedupe_key)
    .bind(DEFAULT_MAX_ATTEMPTS)
    .bind(now)
    .scalar::<i64>()
    .await
}

/// Enqueues an e-mail and dispatches [`DeliverMailOutbox`] if a new row was inserted.
pub async fn enqueue_and_dispatch(mail: NewOutboxMail) -> laravel::Result<Option<i64>> {
    let id = enqueue(mail).await?;
    if id.is_some() {
        let _ = laravel::queue::dispatch(DeliverMailOutbox::default()).await;
    }
    Ok(id)
}

/// Recent failed outbox rows for a user (or the whole firm when `is_admin` is true). Never returns PII.
pub async fn recent_failures(firm_id: i64, user_id: i64, is_admin: bool) -> laravel::Result<Vec<OutboxFailureRow>> {
    if is_admin {
        return db::query!(
            "SELECT id, category, status, attempts, max_attempts, last_error, updated_at
             FROM mail_outbox
             WHERE firm_id = {firm_id} AND status = 'failed'
             ORDER BY updated_at DESC, id DESC
             LIMIT 10"
        )
        .select_as::<OutboxFailureRow>()
        .await;
    }
    db::query!(
        "SELECT id, category, status, attempts, max_attempts, last_error, updated_at
         FROM mail_outbox
         WHERE firm_id = {firm_id} AND recipient_user_id = {user_id} AND status = 'failed'
         ORDER BY updated_at DESC, id DESC
         LIMIT 10"
    )
    .select_as::<OutboxFailureRow>()
    .await
}
