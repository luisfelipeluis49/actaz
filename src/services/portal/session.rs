use crate::models::{Contact, Firm, PortalAccess, PortalSession};
use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::access::revoke_all_for_contact;
use super::login::load_login_subject;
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
    if !session_is_live(&session, now) {
        return Ok(None);
    }

    let Some((contact, access)) = load_login_subject(firm.id, session.contact_id).await? else {
        return Ok(None);
    };

    update!(session { last_activity_at: now }).await?;

    Ok(Some(AuthenticatedPortalClient {
        firm: firm.clone(),
        contact,
        access,
        session,
    }))
}

/// Not revoked, not past its absolute expiry, and not idle for longer than the idle window.
fn session_is_live(session: &PortalSession, now: Timestamp) -> bool {
    session.revoked_at.is_none()
        && session.expires_at >= now
        && session.last_activity_at + SESSION_IDLE_MINUTES.minutes() >= now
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
