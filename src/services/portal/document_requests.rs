//! E-mails that tell a client about documents requested in the portal (#62, ADR 0058).

use crate::mail::PortalDocumentRequestMail;
use crate::models::{Contact, DocumentRequirement, Firm, LegalCase, PortalAccess};
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_DOCUMENT_REQUEST, DeliverMailOutbox, NewOutboxMail};
use laravel::db;
use laravel::queue;

use super::normalize_email;

/// States of a requested document in which the client still has something to send.
pub const OPEN_REQUEST_STATUSES: [&str; 3] = ["pendente", "requer_atencao", "recusado"];

/// Tells the client about one requested document. `false` when they were not told: the case is not released to them,
/// they have no e-mail address or no access to the portal. `portal_origin` is the address of the firm's site.
pub async fn notify_document_request(
    firm: &Firm,
    requirement: &mut DocumentRequirement,
    portal_origin: &str,
) -> laravel::Result<bool> {
    let ids = vec![requirement.id];
    let sent = send_request_mail(
        firm,
        requirement.legal_case_id,
        requirement.contact_id,
        ids,
        portal_origin,
    )
    .await?;
    if sent {
        requirement.portal_notified_at = Some(laravel::now().timestamp());
    }
    Ok(sent)
}

/// One e-mail for the open requests the client has not heard of yet, when their case is released after the requests.
pub async fn notify_open_requests(firm: &Firm, legal_case: &LegalCase, portal_origin: &str) -> laravel::Result<bool> {
    let Some(contact_id) = legal_case.contact_id else {
        return Ok(false);
    };
    let waiting = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(firm.id)
                & DocumentRequirement::legal_case_id.eq(legal_case.id)
                & DocumentRequirement::contact_id.eq(contact_id)
                & DocumentRequirement::portal_requested.eq(true)
                & DocumentRequirement::portal_notified_at.is_null()
                & DocumentRequirement::status.is_in(OPEN_REQUEST_STATUSES.to_vec()),
        )
        .get()
        .await?;
    if waiting.is_empty() {
        return Ok(false);
    }
    let ids = waiting.into_iter().map(|requirement| requirement.id).collect();
    send_request_mail(firm, legal_case.id, contact_id, ids, portal_origin).await
}

/// The client's name and address, if they may sign in and open the case.
async fn reachable_client(firm_id: i64, case_id: i64, contact_id: i64) -> laravel::Result<Option<(String, String)>> {
    let released = LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::released_to_client(firm_id, contact_id))
        .exists()
        .await?;
    let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
    if !released || !access.is_some_and(|access| access.is_login_allowed()) {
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

async fn send_request_mail(
    firm: &Firm,
    case_id: i64,
    contact_id: i64,
    requirement_ids: Vec<i64>,
    portal_origin: &str,
) -> laravel::Result<bool> {
    let Some((contact_name, email)) = reachable_client(firm.id, case_id, contact_id).await? else {
        return Ok(false);
    };
    let message = PortalDocumentRequestMail {
        firm_name: firm.name.clone(),
        contact_name,
        portal_url: format!("{portal_origin}/portal/processos/{case_id}"),
    };
    let outbox_mail = NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: email,
        subject: message.subject(),
        text_body: message.text_body(),
        category: CATEGORY_PORTAL_DOCUMENT_REQUEST.to_string(),
        dedupe_key: None,
    };
    store_notice(firm.id, requirement_ids, outbox_mail).await?;
    let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    Ok(true)
}

/// Marks the requests as announced and puts the e-mail in the outbox, both or neither.
async fn store_notice(firm_id: i64, requirement_ids: Vec<i64>, mail: NewOutboxMail) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        db::query!(
            "UPDATE document_requirements SET portal_notified_at = {now}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...requirement_ids})"
        )
        .update()
        .await?;
        mail_outbox::enqueue_in_tx(tx, mail).await
    })
    .await?;
    Ok(())
}
