use crate::models::{Contact, Firm, PortalAccess, PortalSession};
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;

use super::access::revoke_all_for_contact;
use super::{SESSION_IDLE_MINUTES, ct_eq_str, record_audit, sha256_hex};

pub struct AuthenticatedPortalClient {
    pub firm: Firm,
    pub contact: Contact,
    pub access: PortalAccess,
    pub session: PortalSession,
}

/// Resolves and validates a portal session cookie for the resolved firm.
pub async fn authenticate_session(
    firm: &Firm,
    raw_session_token: &str,
) -> laravel::Result<Option<AuthenticatedPortalClient>> {
    let trimmed = raw_session_token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let token_hash = sha256_hex(trimmed);
    let Some(mut session) = PortalSession::query()
        .filter(PortalSession::firm_id.eq(firm.id) & PortalSession::token_hash.eq(&token_hash))
        .first()
        .await?
    else {
        return Ok(None);
    };

    if !ct_eq_str(&session.token_hash, &token_hash) {
        return Ok(None);
    }

    let now = laravel::now().timestamp();
    if session.revoked_at.is_some()
        || session.expires_at < now
        || session.last_activity_at + SESSION_IDLE_MINUTES.minutes() < now
    {
        return Ok(None);
    }

    let Some(contact) = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::id.eq(session.contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
    else {
        return Ok(None);
    };

    let Some(access) = PortalAccess::find_for_contact(firm.id, contact.id).await? else {
        return Ok(None);
    };
    if !access.is_login_allowed() {
        return Ok(None);
    }

    update!(session { last_activity_at: now }).await?;

    Ok(Some(AuthenticatedPortalClient {
        firm: firm.clone(),
        contact,
        access,
        session,
    }))
}

pub async fn logout_session(
    client: &AuthenticatedPortalClient,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let mut session = client.session.clone();
    update!(session { revoked_at: Some(now) }).await?;
    record_audit(
        client.firm.id,
        Some(client.contact.id),
        None,
        None,
        "portal.logout",
        ip,
        user_agent,
        json!({}),
    )
    .await?;
    Ok(())
}

pub async fn logout_everywhere(
    client: &AuthenticatedPortalClient,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    revoke_all_for_contact(client.firm.id, client.contact.id).await?;
    record_audit(
        client.firm.id,
        Some(client.contact.id),
        None,
        None,
        "portal.logout_everywhere",
        ip,
        user_agent,
        json!({}),
    )
    .await?;
    Ok(())
}
