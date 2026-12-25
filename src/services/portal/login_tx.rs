use crate::models::{Contact, Firm, PortalAccess, PortalLoginToken};
use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::access::cancel_waiting_mails;
use super::login::load_login_subject;
use super::{SESSION_MAX_HOURS, ct_eq_str, email_hash, generate_token, record_audit, sha256_hex, trimmed_or_none};

/// Atomically consumes `token`, invalidates remaining open tokens for the contact, activates
/// `portal_accesses`, and creates the portal session inside a single DB transaction.
pub(super) async fn complete_login(
    firm: &Firm,
    token: &mut PortalLoginToken,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let Some((contact, _)) = load_login_subject(firm.id, token.contact_id).await? else {
        return Ok(None);
    };
    let device = [
        encrypt_optional(trimmed_or_none(ip))?,
        encrypt_optional(trimmed_or_none(user_agent))?,
    ];
    let Some(raw_session) = db::transaction(async |tx| open_session_tx(tx, token, &device).await).await? else {
        return Ok(None);
    };
    record_audit(
        firm.id,
        Some(contact.id),
        None,
        None,
        "portal.login.succeeded",
        ip,
        user_agent,
        json!({}),
    )
    .await?;
    Ok(Some((contact, raw_session)))
}

/// `None` when the access, the address or the token no longer allows this login. `device`: encrypted IP and browser.
async fn open_session_tx(
    tx: &mut Transaction<'_>,
    token: &PortalLoginToken,
    [ip, user_agent]: &[Option<String>; 2],
) -> laravel::Result<Option<String>> {
    let now = laravel::now().timestamp();
    let (firm_id, contact_id) = (token.firm_id, token.contact_id);
    let Some(access) = lock_address_tx(tx, (firm_id, contact_id), &token.email_hash).await? else {
        return Ok(None);
    };
    if !consume_token_tx(tx, firm_id, token.id, now).await? {
        return Ok(None);
    }
    invalidate_other_tokens_tx(tx, firm_id, contact_id, now).await?;
    activate_portal_access_tx(tx, firm_id, &access, now).await?;
    let raw = create_session_tx(tx, firm_id, contact_id, now, ip.as_deref(), user_agent.as_deref()).await?;
    Ok(Some(raw))
}

fn encrypt_optional(value: Option<String>) -> laravel::Result<Option<String>> {
    value.map(|v| crypt::encrypt_string(&v)).transpose()
}

/// Locks the access and returns it when it still allows a login and the contact still has the address that the login was
/// asked for. A change of the address takes the same lock before it ends the logins (`end_access_of_old_email_tx`), and a
/// suspension or revocation writes the same row, so no login outlives them or brings the access back.
pub(super) async fn lock_address_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    asked_hash: &str,
) -> laravel::Result<Option<PortalAccess>> {
    // The contact before its access, as an edit and a merge do.
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR KEY SHARE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?;
    lock_portal_access_tx(tx, firm_id, contact_id).await?;
    // Both are read after the wait for the lock, so they are what a change has just saved.
    let email = tx
        .query("SELECT email FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<Option<String>>()
        .await?
        .flatten();
    if !email.is_some_and(|email| ct_eq_str(&email_hash(firm_id, &email), asked_hash)) {
        return Ok(None);
    }
    let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
    Ok(access.filter(PortalAccess::is_login_allowed))
}

pub(super) async fn lock_portal_access_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM portal_accesses WHERE firm_id = $1 AND contact_id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?;
    Ok(())
}

async fn activate_portal_access_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    access: &PortalAccess,
    now: Timestamp,
) -> laravel::Result<()> {
    let activated_at = access.activated_at.or(Some(now));
    let privacy_acknowledged_at = access.privacy_acknowledged_at.or(Some(now));
    tx.query(
        "UPDATE portal_accesses
         SET status = 'ativo', activated_at = $1, privacy_acknowledged_at = $2, last_login_at = $3, updated_at = $3
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(activated_at)
    .bind(privacy_acknowledged_at)
    .bind(now)
    .bind(firm_id)
    .bind(access.id)
    .update()
    .await?;
    Ok(())
}

/// Ends the logins that were sent to an e-mail address that the contact no longer has, and the sessions they opened.
/// E-mails that still wait for the old address do not leave either. Call it inside a transaction.
pub(crate) async fn end_access_of_old_email_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    // The login takes this lock too, so no session starts in between.
    lock_portal_access_tx(tx, firm_id, contact_id).await?;
    invalidate_other_tokens_tx(tx, firm_id, contact_id, now).await?;
    tx.query(
        "UPDATE portal_sessions SET revoked_at = $1, updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3 AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    cancel_waiting_mails(firm_id, contact_id).await
}

/// Invalidates remaining unused tokens for `contact_id` once a real login succeeds.
async fn invalidate_other_tokens_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE portal_login_tokens SET consumed_at = $1
         WHERE firm_id = $2 AND contact_id = $3 AND consumed_at IS NULL",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

/// Single-use: consumes the token atomically. Returns false when another request already used it.
async fn consume_token_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    token_id: i64,
    now: Timestamp,
) -> laravel::Result<bool> {
    let updated = tx
        .query(
            "UPDATE portal_login_tokens SET consumed_at = $1
             WHERE id = $2 AND firm_id = $3 AND consumed_at IS NULL",
        )
        .bind(now)
        .bind(token_id)
        .bind(firm_id)
        .update()
        .await?;
    Ok(updated != 0)
}

async fn create_session_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
    ip_encrypted: Option<&str>,
    ua_encrypted: Option<&str>,
) -> laravel::Result<String> {
    let raw_session = generate_token();
    let session_hash = sha256_hex(&raw_session);
    let expires_at = now + SESSION_MAX_HOURS.hours();
    tx.query(
        "INSERT INTO portal_sessions (
            firm_id, contact_id, token_hash, ip_address_encrypted, user_agent_encrypted,
            last_activity_at, expires_at, created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $6, $6)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(session_hash)
    .bind(ip_encrypted)
    .bind(ua_encrypted)
    .bind(now)
    .bind(expires_at)
    .statement()
    .await?;
    Ok(raw_session)
}
