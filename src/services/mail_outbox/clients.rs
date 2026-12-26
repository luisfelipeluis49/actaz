//! The e-mails of one client of the portal (#519): sent under their contact, limited, cancelled and erased with it.

use laravel::db;
use laravel::time::{Timestamp, ToSpan};

use super::{NewOutboxMail, STATUS_CANCELLED, STATUS_PENDING, STATUS_PROCESSING, STATUS_SENT, enqueue};
use crate::support::lenient_encrypted::LenientEncrypted;

/// A client gets the same kind of e-mail at most once in this many minutes.
pub const CLIENT_MAIL_INTERVAL_MINUTES: i64 = 10;

/// An e-mail that has not left yet, or left less than [`CLIENT_MAIL_INTERVAL_MINUTES`] ago.
#[derive(db::FromRow)]
pub struct RecentClientMail {
    pub id: i64,
    pub status: String,
    pub next_attempt_at: Timestamp,
    sent_at: Option<Timestamp>,
    recipient_email_encrypted: LenientEncrypted<String>,
}

impl RecentClientMail {
    pub fn is_waiting(&self) -> bool {
        self.status == STATUS_PENDING
    }

    /// An address that cannot be read is not known to be this one.
    pub fn went_to(&self, email: &str) -> bool {
        let recipient = self.recipient_email_encrypted.read("mail_outbox", self.id);
        matches!(recipient, Ok(Some(recipient)) if recipient == email)
    }

    /// When the next e-mail of the kind may leave.
    pub fn next_allowed_at(&self) -> Timestamp {
        let left_at = self.sent_at.unwrap_or_else(|| laravel::now().timestamp());
        left_at + CLIENT_MAIL_INTERVAL_MINUTES.minutes()
    }
}

/// Holds the contact until the transaction ends, so that two requests at once cannot both pass the limit.
pub async fn lock_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR NO KEY UPDATE")
        .select_as::<(i64,)>()
        .await?;
    Ok(())
}

/// The newest e-mail of the kind that counts against the limit. A failed or cancelled one does not.
pub async fn recent_for_contact(
    firm_id: i64,
    contact_id: i64,
    category: &str,
) -> laravel::Result<Option<RecentClientMail>> {
    let since = laravel::now().timestamp() - CLIENT_MAIL_INTERVAL_MINUTES.minutes();
    let mut rows = db::query!(
        "SELECT id, status, next_attempt_at, sent_at, recipient_email_encrypted
         FROM mail_outbox
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND category = {category}
           AND (status IN ({STATUS_PENDING}, {STATUS_PROCESSING}) OR (status = {STATUS_SENT} AND sent_at > {since}))
         ORDER BY id DESC LIMIT 1"
    )
    .select_as::<RecentClientMail>()
    .await?;
    Ok(rows.pop())
}

/// Puts an e-mail to a client in the outbox, to leave at `not_before`. Call it inside a transaction.
pub async fn enqueue_for_contact(
    mail: NewOutboxMail,
    contact_id: i64,
    not_before: Timestamp,
) -> laravel::Result<Option<i64>> {
    let firm_id = mail.firm_id;
    let Some(id) = enqueue(mail).await? else {
        return Ok(None);
    };
    db::query!(
        "UPDATE mail_outbox SET contact_id = {contact_id}, next_attempt_at = {not_before}
         WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    Ok(Some(id))
}

/// Stops the e-mails to a contact that have not left yet, and says how many. `category`: only of this kind.
pub async fn cancel_for_contact(firm_id: i64, contact_id: i64, category: Option<&str>) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE mail_outbox SET status = {STATUS_CANCELLED}, claim_token = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
           AND status IN ({STATUS_PENDING}, {STATUS_PROCESSING})
           AND ({category}::text IS NULL OR category = {category})"
    )
    .update()
    .await
}

/// The contact of the portal an e-mail goes to.
pub async fn contact_of(firm_id: i64, mail_id: i64) -> laravel::Result<Option<i64>> {
    let contact = db::query!("SELECT contact_id FROM mail_outbox WHERE firm_id = {firm_id} AND id = {mail_id}")
        .scalar::<Option<i64>>()
        .await?;
    Ok(contact.flatten())
}

/// Stops one e-mail that has not left yet.
pub async fn cancel_one(firm_id: i64, mail_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE mail_outbox SET status = {STATUS_CANCELLED}, claim_token = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {mail_id} AND status IN ({STATUS_PENDING}, {STATUS_PROCESSING})"
    )
    .update()
    .await?;
    Ok(())
}

/// Deletes every e-mail to a contact, with the name and the address in it, for an erasure or an anonymization.
pub async fn erase_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<u64> {
    db::query!("DELETE FROM mail_outbox WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await
}
