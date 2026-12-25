use crate::models::PortalAccess;
use crate::services::mail_outbox;
use laravel::db;
use laravel::model::update;
use serde_json::json;

use super::document_releases::{EndOf, end_document_releases};
use super::document_requests::{forget_announcements, withdraw_empty_notices};
use super::invoice_releases::end_invoice_releases;
use super::news::forget_undelivered_news;
use super::record_audit;

/// Disables portal visibility on a case and its child items when the case is sealed (Art. 189 CPC) or gets another
/// client. A text that is saved but not shown was written for the same client, so it goes too.
pub async fn disable_for_sealed_case(firm_id: i64, legal_case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE publications SET portal_visible = false, portal_summary_encrypted = NULL,
         portal_summary_draft_encrypted = NULL, portal_summary_approved_by_id = NULL,
         portal_summary_approved_at = NULL
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}
           AND (portal_visible OR portal_summary_encrypted IS NOT NULL OR portal_summary_draft_encrypted IS NOT NULL)"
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
         portal_due_on = NULL, portal_client_message_encrypted = NULL, portal_notified_at = NULL
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}
           AND (portal_requested OR portal_instruction_encrypted IS NOT NULL
                OR portal_client_message_encrypted IS NOT NULL)"
    )
    .update()
    .await?;
    end_releases(firm_id, EndOf::Case(legal_case_id)).await?;
    withdraw_empty_notices_of_case(firm_id, legal_case_id).await
}

/// [`withdraw_empty_notices`] for the client of a case.
pub async fn withdraw_empty_notices_of_case(firm_id: i64, legal_case_id: i64) -> laravel::Result<()> {
    let client = db::query!("SELECT contact_id FROM legal_cases WHERE firm_id = {firm_id} AND id = {legal_case_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    if let Some(contact_id) = client {
        withdraw_empty_notices(firm_id, contact_id).await?;
    }
    Ok(())
}

async fn end_releases(firm_id: i64, end: EndOf) -> laravel::Result<()> {
    end_document_releases(firm_id, end).await?;
    end_invoice_releases(firm_id, end).await
}

/// Ends everything released to a contact who loses the portal for good, goes into another contact, or is erased. Nobody
/// inherits it, and a new access starts with nothing.
pub async fn end_releases_of_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    end_releases(firm_id, EndOf::Contact(contact_id)).await
}

/// `404` unless this contact may still sign in, for a file that took a while to prepare.
pub(super) async fn ensure_live(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
    match access {
        Some(access) if access.is_login_allowed() => Ok(()),
        _ => Err(laravel::abort(404)),
    }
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
    cancel_waiting_mails(firm_id, contact_id).await?;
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
    end_releases_of_contact(firm_id, contact_id).await?;
    revoke_all_for_contact(firm_id, contact_id).await?;
    cancel_waiting_mails(firm_id, contact_id).await?;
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

/// Nothing goes out to a client who may no longer sign in, or to an address that is no longer theirs. Requests and
/// releases whose e-mail is stopped count as unannounced, so the next one, or an invitation, tells the client.
pub async fn cancel_waiting_mails(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    if mail_outbox::cancel_for_contact(firm_id, contact_id, None).await? > 0 {
        forget_announcements(firm_id, contact_id).await?;
        forget_undelivered_news(firm_id, contact_id).await?;
    }
    Ok(())
}
