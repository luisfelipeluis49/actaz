//! E-mails that tell a client about documents requested in the portal (#62, ADR 0058).

use crate::mail::PortalDocumentRequestMail;
use crate::models::{Contact, DocumentRequirement, Firm, LegalCase, PortalAccess};
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_DOCUMENT_REQUEST, DeliverMailOutbox, NewOutboxMail};
use laravel::db;
use laravel::queue;

use super::login_tx::lock_portal_access_tx;
use super::news::withdraw_notice_without_news;
use super::normalize_email;

/// States of a requested document in which the client still has something to send.
pub const OPEN_REQUEST_STATUSES: [&str; 3] = ["pendente", "requer_atencao", "recusado"];

/// What becomes of the e-mail about the requests, or the releases, a client has not heard of yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestNotice {
    /// No e-mail: nothing new to tell, or the client cannot be told now. What is new stays unannounced.
    None,
    /// It leaves with the next run of the outbox.
    Queued,
    /// One left a short while ago, so the next one waits until the interval is over.
    QueuedForLater,
}

/// Puts one e-mail in the outbox for all requests this client has not heard of yet, in every case released to them.
/// They get at most one in `CLIENT_MAIL_INTERVAL_MINUTES`; a request made in between waits for the next one, so none is
/// lost. `portal_origin` is the address of the firm's site.
pub async fn notify_open_requests(firm: &Firm, contact_id: i64, portal_origin: &str) -> laravel::Result<RequestNotice> {
    // In production the log delivers nothing: a request marked as announced would never be announced again.
    if mail_goes_to_the_log(&laravel::config()) {
        return Ok(RequestNotice::None);
    }
    let notice = db::transaction(async |tx| {
        mail_outbox::lock_contact(firm.id, contact_id).await?;
        // A suspension or a new address waits for this lock and then stops the e-mail, or is already read here.
        lock_portal_access_tx(tx, firm.id, contact_id).await?;
        let Some(client) = reachable_client(firm.id, contact_id).await? else {
            return Ok(RequestNotice::None);
        };
        let waiting = open_requests(firm.id, contact_id).await?;
        let waiting: Vec<i64> = waiting.iter().filter(|r| !r.announced).map(|r| r.id).collect();
        if waiting.is_empty() {
            return Ok(RequestNotice::None);
        }
        mark_announced(firm.id, waiting).await?;
        let (notice, _) = queue_notice(contact_id, request_mail(firm, client, portal_origin)).await?;
        Ok(notice)
    })
    .await?;
    if notice != RequestNotice::None {
        let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    }
    Ok(notice)
}

fn request_mail(firm: &Firm, (contact_name, email): (String, String), portal_origin: &str) -> NewOutboxMail {
    let message = PortalDocumentRequestMail {
        firm_name: firm.name.clone(),
        contact_name,
        portal_url: format!("{portal_origin}/portal"),
    };
    NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: email,
        subject: message.subject(),
        text_body: message.text_body(),
        category: CATEGORY_PORTAL_DOCUMENT_REQUEST.to_string(),
        dedupe_key: None,
    }
}

/// Queues an e-mail, or finds the one of its kind that has not left yet: the text says nothing particular, so that one
/// speaks for newer things too. Returns the e-mail that tells the client.
pub(super) async fn queue_notice(
    contact_id: i64,
    mail: NewOutboxMail,
) -> laravel::Result<(RequestNotice, Option<i64>)> {
    let now = laravel::now().timestamp();
    let recent = mail_outbox::recent_for_contact(mail.firm_id, contact_id, &mail.category).await?;
    let (leaves_at, waiting) = match &recent {
        None => (now, None),
        Some(recent) if recent.is_waiting() => (recent.next_attempt_at, Some(recent.id)),
        Some(recent) => (recent.next_allowed_at(), None),
    };
    let mail_id = match waiting {
        Some(id) => Some(id),
        None => mail_outbox::enqueue_for_contact(mail, contact_id, leaves_at).await?,
    };
    let notice = if leaves_at > now {
        RequestNotice::QueuedForLater
    } else {
        RequestNotice::Queued
    };
    Ok((notice, mail_id))
}

pub(super) struct OpenRequest {
    pub(super) id: i64,
    announced: bool,
}

/// What the client still has to send, in the cases released to them.
pub(super) async fn open_requests(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<OpenRequest>> {
    let released = LegalCase::ids_released_to_client(firm_id, contact_id).await?;
    if released.is_empty() {
        return Ok(Vec::new());
    }
    let requests = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(firm_id)
                & DocumentRequirement::legal_case_id.is_in(released)
                & DocumentRequirement::contact_id.eq(contact_id)
                & DocumentRequirement::portal_requested.eq(true)
                & DocumentRequirement::status.is_in(OPEN_REQUEST_STATUSES.to_vec()),
        )
        .get()
        .await?;
    Ok(requests
        .into_iter()
        .map(|request| OpenRequest {
            id: request.id,
            announced: request.portal_notified_at.is_some(),
        })
        .collect())
}

pub(super) async fn mark_announced(firm_id: i64, requirement_ids: Vec<i64>) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE document_requirements SET portal_notified_at = {now}, updated_at = {now}
         WHERE firm_id = {firm_id} AND id IN ({...requirement_ids})"
    )
    .update()
    .await?;
    Ok(())
}

/// After their e-mail was cancelled, the requests of a contact count as unannounced again.
pub(super) async fn forget_announcements(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE document_requirements SET portal_notified_at = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND portal_notified_at IS NOT NULL"
    )
    .update()
    .await?;
    Ok(())
}

/// Stops the e-mails that would tell this client about nothing: the request or the release was withdrawn, or the case
/// has another client now.
pub async fn withdraw_empty_notices(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    withdraw_notice_without_requests(firm_id, contact_id).await?;
    withdraw_notice_without_news(firm_id, contact_id).await
}

async fn withdraw_notice_without_requests(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    if !open_requests(firm_id, contact_id).await?.is_empty() {
        return Ok(());
    }
    let category = Some(CATEGORY_PORTAL_DOCUMENT_REQUEST);
    if mail_outbox::cancel_for_contact(firm_id, contact_id, category).await? > 0 {
        forget_announcements(firm_id, contact_id).await?;
    }
    Ok(())
}

/// The client's name and address, if they may sign in.
pub(super) async fn reachable_client(firm_id: i64, contact_id: i64) -> laravel::Result<Option<(String, String)>> {
    let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
    if !access.is_some_and(|access| access.is_login_allowed()) {
        return Ok(None);
    }
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?;
    Ok(contact.and_then(|contact| {
        let email = contact
            .email
            .as_deref()
            .map(normalize_email)
            .filter(|e| !e.is_empty())?;
        Some((contact.name, email))
    }))
}
