use crate::models::PortalAccess;
use crate::services::mail_outbox;
use laravel::db;
use laravel::model::update;
use serde_json::json;

use super::document_requests::{forget_announcements, withdraw_notice_without_requests};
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
    // A notice about these requests may still wait in the outbox.
    let client = db::query!("SELECT contact_id FROM legal_cases WHERE firm_id = {firm_id} AND id = {legal_case_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    if let Some(contact_id) = client {
        withdraw_notice_without_requests(firm_id, contact_id).await?;
    }
    Ok(())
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

/// Nothing goes out to a client who may no longer sign in, or to an address that is no longer theirs. Requests whose
/// e-mail is stopped count as unannounced, so the next invitation, release or request tells the client.
pub async fn cancel_waiting_mails(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    if mail_outbox::cancel_for_contact(firm_id, contact_id, None).await? > 0 {
        forget_announcements(firm_id, contact_id).await?;
    }
    Ok(())
}
