use crate::models::{Contact, Firm, PortalAccess};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::json;

use super::{PRIVACY_NOTICE_VERSION, record_audit};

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

/// Invites or re-invites a contact to the client portal.
pub async fn invite_contact(
    firm: &Firm,
    contact: &Contact,
    actor_user_id: i64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<PortalAccess> {
    let now = laravel::now().timestamp();
    let existing = PortalAccess::find_for_contact(firm.id, contact.id).await?;
    let access = match existing {
        Some(acc) => reinvite_access(acc, actor_user_id, now).await?,
        None => create_invitation(firm.id, contact.id, actor_user_id, now).await?,
    };

    record_audit(
        firm.id,
        Some(contact.id),
        None,
        Some(actor_user_id),
        "portal.access.invited",
        ip,
        user_agent,
        json!({}),
    )
    .await?;

    Ok(access)
}

async fn reinvite_access(mut acc: PortalAccess, actor_user_id: i64, now: Timestamp) -> laravel::Result<PortalAccess> {
    update!(acc {
        status: "convidado".to_string(),
        invited_by_id: Some(actor_user_id),
        invited_at: Some(now),
        suspended_at: None::<Timestamp>,
        revoked_at: None::<Timestamp>,
        legal_basis: "lgpd_7_v".to_string(),
        privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
    })
    .await?;
    Ok(acc)
}

async fn create_invitation(
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    now: Timestamp,
) -> laravel::Result<PortalAccess> {
    let access = create!(PortalAccess {
        firm_id,
        contact_id,
        status: "convidado".to_string(),
        invited_by_id: Some(actor_user_id),
        invited_at: Some(now),
        legal_basis: "lgpd_7_v".to_string(),
        privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
    })
    .await?;
    Ok(access)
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
