use crate::mail::PortalInvitationMail;
use crate::models::{Contact, Firm, PortalAccess};
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_INVITATION, DeliverMailOutbox, NewOutboxMail};
use laravel::db;
use laravel::model::{create, update};
use laravel::queue;
use laravel::time::Timestamp;
use serde_json::json;

use super::{PRIVACY_NOTICE_VERSION, normalize_email, record_audit};

/// Disables portal visibility on a case and its child items when the case is sealed (Art. 189 CPC).
pub async fn disable_for_sealed_case(firm_id: i64, legal_case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE publications SET portal_visible = false, portal_summary_encrypted = NULL,
         portal_summary_draft_encrypted = NULL, portal_summary_approved_by_id = NULL,
         portal_summary_approved_at = NULL
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id} AND portal_visible = true"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE deadlines SET portal_visible = false
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id} AND portal_visible = true"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE document_requirements SET portal_requested = false, portal_instruction_encrypted = NULL,
         portal_due_on = NULL, portal_client_message_encrypted = NULL
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id} AND portal_requested = true"
    )
    .update()
    .await?;
    Ok(())
}

/// Who invites, and where the client finds the portal.
pub struct Invitation<'a> {
    pub actor_user_id: i64,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    /// The address of the firm's site.
    pub portal_origin: &'a str,
}

/// Invites or re-invites a contact to the client portal and e-mails them the invitation: both happen, or neither.
/// `email` is the contact's address.
pub async fn invite_contact(
    firm: &Firm,
    contact: &Contact,
    email: &str,
    invitation: Invitation<'_>,
) -> laravel::Result<PortalAccess> {
    let access = db::transaction(async |_| {
        let mail_id = mail_outbox::enqueue(invitation_mail(firm, contact, email, invitation.portal_origin)).await?;
        let access = store_invitation(firm.id, contact.id, invitation.actor_user_id, mail_id).await?;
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
        Ok(access)
    })
    .await?;
    let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    Ok(access)
}

fn invitation_mail(firm: &Firm, contact: &Contact, email: &str, portal_origin: &str) -> NewOutboxMail {
    let message = PortalInvitationMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        login_url: format!("{portal_origin}/portal/entrar"),
    };
    NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: normalize_email(email),
        subject: message.subject(),
        text_body: message.text_body(),
        category: CATEGORY_PORTAL_INVITATION.to_string(),
        // Every click on "Reenviar convite" is an e-mail of its own.
        dedupe_key: None,
    }
}

async fn store_invitation(
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    mail_id: Option<i64>,
) -> laravel::Result<PortalAccess> {
    let now = laravel::now().timestamp();
    if let Some(mut access) = PortalAccess::find_for_contact(firm_id, contact_id).await? {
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
        return Ok(access);
    }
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
    .await
}

/// Where the e-mail of the last invitation stands in the outbox: `pending`, `processing`, `sent` or `failed`.
pub async fn invitation_mail_status(access: &PortalAccess) -> laravel::Result<Option<String>> {
    let Some(mail_id) = access.invitation_mail_id else {
        return Ok(None);
    };
    db::query!("SELECT status FROM mail_outbox WHERE firm_id = {access.firm_id} AND id = {mail_id}")
        .scalar::<String>()
        .await
}

pub async fn suspend_access(
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let Some(mut access) = PortalAccess::find_for_contact(firm_id, contact_id).await? else {
        return Err(laravel::abort(404));
    };
    let now = laravel::now().timestamp();
    update!(access {
        status: "suspenso".to_string(),
        suspended_at: Some(now),
    })
    .await?;
    revoke_all_for_contact(firm_id, contact_id).await?;
    record_audit(
        firm_id,
        Some(contact_id),
        None,
        Some(actor_user_id),
        "portal.access.suspended",
        ip,
        user_agent,
        json!({}),
    )
    .await?;
    Ok(())
}

pub async fn revoke_access(
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let Some(mut access) = PortalAccess::find_for_contact(firm_id, contact_id).await? else {
        return Err(laravel::abort(404));
    };
    let now = laravel::now().timestamp();
    update!(access {
        status: "revogado".to_string(),
        revoked_at: Some(now),
    })
    .await?;
    revoke_all_for_contact(firm_id, contact_id).await?;
    record_audit(
        firm_id,
        Some(contact_id),
        None,
        Some(actor_user_id),
        "portal.access.revoked",
        ip,
        user_agent,
        json!({}),
    )
    .await?;
    Ok(())
}

pub async fn revoke_all_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE portal_sessions SET revoked_at = {now}, updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND revoked_at IS NULL"
    )
    .update()
    .await?;
    db::query!("DELETE FROM portal_login_tokens WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}
