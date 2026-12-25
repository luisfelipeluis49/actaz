//! Invitations to the client portal and the e-mail behind them (#519, ADR 0058).

use crate::mail::PortalInvitationMail;
use crate::models::{Contact, Firm, PortalAccess};
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_INVITATION, DeliverMailOutbox, NewOutboxMail};
use crate::support::validation::field_error;
use laravel::db;
use laravel::model::{create, update};
use laravel::queue;
use laravel::time::Timestamp;
use serde_json::json;

use super::document_requests::{mark_announced, notify_open_requests, open_requests};
use super::news::{forget_undelivered_news, mark_told, news_told_by, notify_news};
use super::{PRIVACY_NOTICE_VERSION, normalize_email, record_audit};

/// Who invites, and where the client finds the portal.
pub struct Invitation<'a> {
    pub actor_user_id: i64,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    /// The address of the firm's site.
    pub portal_origin: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationOutcome {
    /// The invitation is in the outbox.
    Queued,
    /// The access works again. The client got the same invitation minutes ago, so no second one goes out.
    AccessRestored,
}

/// Invites or re-invites a contact to the client portal and e-mails them the invitation: both happen, or neither.
/// `email` is the contact's address. The same invitation goes out at most once in `CLIENT_MAIL_INTERVAL_MINUTES`.
pub async fn invite_contact(
    firm: &Firm,
    contact: &Contact,
    email: &str,
    invitation: Invitation<'_>,
) -> laravel::Result<InvitationOutcome> {
    if mail_goes_to_the_log(&laravel::config()) {
        return Err(field_error(
            "portal",
            "O convite não foi enviado: o envio de e-mails ainda não está configurado neste sistema.",
        ));
    }
    let outcome = db::transaction(async |_| store_and_enqueue(firm, contact, email, &invitation).await).await?;
    if outcome == InvitationOutcome::AccessRestored {
        notify_open_requests(firm, contact.id, invitation.portal_origin).await?;
        notify_news(firm, contact.id, invitation.portal_origin).await?;
    }
    let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    Ok(outcome)
}

async fn store_and_enqueue(
    firm: &Firm,
    contact: &Contact,
    email: &str,
    invitation: &Invitation<'_>,
) -> laravel::Result<InvitationOutcome> {
    mail_outbox::lock_contact(firm.id, contact.id).await?;
    let access = PortalAccess::find_for_contact(firm.id, contact.id).await?;
    let recent = mail_outbox::recent_for_contact(firm.id, contact.id, CATEGORY_PORTAL_INVITATION)
        .await?
        .filter(|recent| recent.went_to(&normalize_email(email)));
    let (mail_id, outcome) = match recent {
        Some(_) if access.as_ref().is_some_and(PortalAccess::is_login_allowed) => {
            return Err(field_error(
                "portal",
                "O convite para este e-mail já está na fila ou saiu há menos de 10 minutos. Aguarde antes de reenviar.",
            ));
        }
        Some(recent) => (Some(recent.id), InvitationOutcome::AccessRestored),
        None => {
            let mail_id = enqueue_invitation(firm, contact, email, invitation.portal_origin).await?;
            (mail_id, InvitationOutcome::Queued)
        }
    };
    store_access(access, firm.id, contact.id, invitation.actor_user_id, mail_id).await?;
    record_audit(
        firm.id,
        Some(contact.id),
        None,
        Some(invitation.actor_user_id),
        "portal.access.invited",
        invitation.ip,
        invitation.user_agent,
        json!({}),
    )
    .await?;
    Ok(outcome)
}

/// One e-mail for everything the client has to know: the invitation also says that something is waiting for them.
async fn enqueue_invitation(
    firm: &Firm,
    contact: &Contact,
    email: &str,
    portal_origin: &str,
) -> laravel::Result<Option<i64>> {
    // One to an address that was corrected since must not leave any more.
    mail_outbox::cancel_for_contact(firm.id, contact.id, Some(CATEGORY_PORTAL_INVITATION)).await?;
    forget_undelivered_news(firm.id, contact.id).await?;
    let news = news_told_by(firm.id, contact.id, None).await?;
    let requests: Vec<i64> = open_requests(firm.id, contact.id)
        .await?
        .into_iter()
        .map(|request| request.id)
        .collect();
    let message = PortalInvitationMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        login_url: format!("{portal_origin}/portal/entrar"),
        documents_requested: !requests.is_empty(),
        has_news: !news.is_empty(),
    };
    if !requests.is_empty() {
        mark_announced(firm.id, requests).await?;
    }
    let mail = NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: normalize_email(email),
        subject: message.subject(),
        text_body: message.text_body(),
        category: CATEGORY_PORTAL_INVITATION.to_string(),
        dedupe_key: None,
    };
    let mail_id = mail_outbox::enqueue_for_contact(mail, contact.id, laravel::now().timestamp()).await?;
    mark_told(firm.id, news, mail_id).await?;
    Ok(mail_id)
}

async fn store_access(
    access: Option<PortalAccess>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    mail_id: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let Some(mut access) = access else {
        create!(PortalAccess {
            firm_id,
            contact_id,
            status: "convidado".to_string(),
            invited_by_id: Some(actor_user_id),
            invited_at: Some(now),
            invitation_mail_id: mail_id,
            legal_basis: "lgpd_7_v".to_string(),
            privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
        })
        .await?;
        return Ok(());
    };
    update!(access {
        status: "convidado".to_string(),
        invited_by_id: Some(actor_user_id),
        invited_at: Some(now),
        invitation_mail_id: mail_id,
        suspended_at: None::<Timestamp>,
        revoked_at: None::<Timestamp>,
        legal_basis: "lgpd_7_v".to_string(),
        privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
    })
    .await?;
    Ok(())
}

/// Where the e-mail of the last invitation stands in the outbox (`mail_outbox::STATUS_*`).
pub async fn invitation_mail_status(access: &PortalAccess) -> laravel::Result<Option<String>> {
    let Some(mail_id) = access.invitation_mail_id else {
        return Ok(None);
    };
    db::query!("SELECT status FROM mail_outbox WHERE firm_id = {access.firm_id} AND id = {mail_id}")
        .scalar::<String>()
        .await
}
