use crate::models::{Contact, Firm, PortalAccess, PortalLoginToken};
use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::login::load_login_subject;
use super::{SESSION_MAX_HOURS, generate_token, record_audit, sha256_hex, trimmed_or_none};

/// Atomically consumes `token`, invalidates remaining open tokens for the contact, activates
/// `portal_accesses`, and creates the portal session inside a single DB transaction.
pub(super) async fn complete_login(
    firm: &Firm,
    token: &mut PortalLoginToken,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let now = laravel::now().timestamp();
    let Some((contact, access)) = load_login_subject(firm.id, token.contact_id).await? else {
        return Ok(None);
    };
    let ip_enc = encrypt_optional(trimmed_or_none(ip))?;
    let ua_enc = encrypt_optional(trimmed_or_none(user_agent))?;
    let raw_session = db::transaction(async |tx| {
        lock_portal_access_tx(tx, firm.id, access.id).await?;
        if !consume_token_tx(tx, firm.id, token.id, now).await? {
            return Ok(None);
        }
        invalidate_other_tokens_tx(tx, firm.id, contact.id, now).await?;
        activate_portal_access_tx(tx, firm.id, &access, now).await?;
        let raw = create_session_tx(tx, firm.id, contact.id, now, ip_enc.as_deref(), ua_enc.as_deref()).await?;
        Ok(Some(raw))
    })
    .await?;
    let Some(raw_session) = raw_session else {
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

fn encrypt_optional(value: Option<String>) -> laravel::Result<Option<String>> {
    value.map(|v| crypt::encrypt_string(&v)).transpose()
}

async fn lock_portal_access_tx(tx: &mut Transaction<'_>, firm_id: i64, access_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM portal_accesses WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(access_id)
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
pub(crate) async fn end_access_of_old_email_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    // The login takes this lock too, so no session starts in between.
    tx.query("SELECT id FROM portal_accesses WHERE firm_id = $1 AND contact_id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?;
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
    Ok(())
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
