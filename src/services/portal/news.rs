//! The short e-mail about something released in the portal: a document or an invoice (#519, ADR 0058).

use crate::mail::PortalNewsMail;
use crate::models::Firm;
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_NEWS, DeliverMailOutbox, NewOutboxMail};
use laravel::db;
use laravel::queue;

use super::document_releases::released_documents;
use super::document_requests::{RequestNotice, forget_announcements, open_requests, queue_notice, reachable_client};
use super::invoice_releases::released_invoices;
use super::login_tx::lock_portal_access_tx;

/// What a client may open now and nobody told them about, by the id of the release.
#[derive(Default)]
pub(super) struct News {
    documents: Vec<i64>,
    invoices: Vec<i64>,
}

impl News {
    pub(super) fn is_empty(&self) -> bool {
        self.documents.is_empty() && self.invoices.is_empty()
    }
}

/// The releases of a client that the e-mail `mail_id` told about; with `None`, those that no e-mail told about.
pub(super) async fn news_told_by(firm_id: i64, contact_id: i64, mail_id: Option<i64>) -> laravel::Result<News> {
    let documents = released_documents(firm_id, contact_id, None, None).await?;
    let invoices = released_invoices(firm_id, contact_id, None).await?;
    let told = |by: Option<i64>| by == mail_id;
    Ok(News {
        documents: documents
            .iter()
            .filter(|r| told(r.announced_by_mail_id))
            .map(|r| r.id)
            .collect(),
        invoices: invoices
            .iter()
            .filter(|r| told(r.announced_by_mail_id))
            .map(|r| r.id)
            .collect(),
    })
}

/// Tells the client once about everything released to them that they have not heard of. They get at most one of these
/// e-mails in `CLIENT_MAIL_INTERVAL_MINUTES`, so several releases in a short time make one.
pub async fn notify_news(firm: &Firm, contact_id: i64, portal_origin: &str) -> laravel::Result<RequestNotice> {
    if mail_goes_to_the_log(&laravel::config()) {
        return Ok(RequestNotice::None);
    }
    let notice = db::transaction(async |tx| {
        mail_outbox::lock_contact(firm.id, contact_id).await?;
        // A suspension or a new address waits for this lock and then stops the e-mail, or is already read here.
        lock_portal_access_tx(tx, firm.id, contact_id).await?;
        let Some((_, email)) = reachable_client(firm.id, contact_id).await? else {
            return Ok(RequestNotice::None);
        };
        forget_undelivered_news(firm.id, contact_id).await?;
        let news = news_told_by(firm.id, contact_id, None).await?;
        if news.is_empty() {
            return Ok(RequestNotice::None);
        }
        let (notice, mail_id) = queue_notice(contact_id, news_mail(firm, email, portal_origin)).await?;
        mark_told(firm.id, news, mail_id).await?;
        Ok(notice)
    })
    .await?;
    if notice != RequestNotice::None {
        let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    }
    Ok(notice)
}

fn news_mail(firm: &Firm, recipient_email: String, portal_origin: &str) -> NewOutboxMail {
    let message = PortalNewsMail {
        firm_name: firm.name.clone(),
        portal_url: format!("{portal_origin}/portal"),
    };
    NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email,
        subject: message.subject(),
        text_body: message.text_body(),
        category: CATEGORY_PORTAL_NEWS.to_string(),
        dedupe_key: None,
    }
}

pub(super) async fn mark_told(firm_id: i64, news: News, mail_id: Option<i64>) -> laravel::Result<()> {
    let News { documents, invoices } = news;
    if !documents.is_empty() {
        db::query!(
            "UPDATE portal_document_releases SET announced_by_mail_id = {mail_id}
             WHERE firm_id = {firm_id} AND id IN ({...documents})"
        )
        .update()
        .await?;
    }
    if !invoices.is_empty() {
        db::query!(
            "UPDATE portal_invoice_releases SET announced_by_mail_id = {mail_id}
             WHERE firm_id = {firm_id} AND id IN ({...invoices})"
        )
        .update()
        .await?;
    }
    Ok(())
}

/// What a cancelled e-mail was about counts as untold again, and so does one that failed for good.
pub(super) async fn forget_undelivered_news(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE portal_document_releases r SET announced_by_mail_id = NULL FROM mail_outbox m
         WHERE r.firm_id = {firm_id} AND r.contact_id = {contact_id}
           AND m.firm_id = r.firm_id AND m.id = r.announced_by_mail_id AND m.status IN ('cancelled', 'failed')"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE portal_invoice_releases r SET announced_by_mail_id = NULL FROM mail_outbox m, invoices i
         WHERE r.firm_id = {firm_id} AND i.firm_id = r.firm_id AND i.id = r.invoice_id
           AND i.client_contact_id = {contact_id}
           AND m.firm_id = r.firm_id AND m.id = r.announced_by_mail_id AND m.status IN ('cancelled', 'failed')"
    )
    .update()
    .await?;
    Ok(())
}

/// Stops an e-mail that has not left yet when nothing it told about is there any more.
pub(super) async fn withdraw_notice_without_news(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let recent = mail_outbox::recent_for_contact(firm_id, contact_id, CATEGORY_PORTAL_NEWS).await?;
    let Some(waiting) = recent.filter(|mail| mail.is_waiting()) else {
        return Ok(());
    };
    if news_told_by(firm_id, contact_id, Some(waiting.id)).await?.is_empty() {
        mail_outbox::cancel_for_contact(firm_id, contact_id, Some(CATEGORY_PORTAL_NEWS)).await?;
        // A case that is switched off keeps its releases; they count as untold until it is on again.
        forget_undelivered_news(firm_id, contact_id).await?;
    }
    Ok(())
}

/// Asked right before a notice leaves, whatever made it empty since it was queued: whether the client may still sign in
/// and still finds what it speaks about. A notice about nothing is cancelled here.
pub async fn notice_may_leave(firm_id: i64, mail_id: i64, category: &str) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        let Some(contact_id) = mail_outbox::contact_of(firm_id, mail_id).await? else {
            return Ok(true);
        };
        let is_news = category == CATEGORY_PORTAL_NEWS;
        let has_content = if is_news {
            !news_told_by(firm_id, contact_id, Some(mail_id)).await?.is_empty()
        } else {
            !open_requests(firm_id, contact_id).await?.is_empty()
        };
        if has_content && reachable_client(firm_id, contact_id).await?.is_some() {
            return Ok(true);
        }
        mail_outbox::cancel_one(firm_id, mail_id).await?;
        if is_news {
            forget_undelivered_news(firm_id, contact_id).await?;
        } else {
            forget_announcements(firm_id, contact_id).await?;
        }
        Ok(false)
    })
    .await
}
