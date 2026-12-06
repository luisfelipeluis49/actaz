//! Client portal authentication, visibility, auditing, retention, and erasure (#62, ADR 0058).

use laravel::crypt::{self, Cipher, Encrypted, Encrypter};
use laravel::db;
use laravel::mail;
use laravel::model::{create, update};
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::mail::{PortalDocumentRequestMail, PortalLoginCodeMail};
use crate::models::{
    Contact, DocumentRequirement, Firm, PortalAccess, PortalAuditLog, PortalLoginToken, PortalSession,
};
use crate::services::retention::{self, with_erasure};

pub const PORTAL_SESSION_COOKIE: &str = "actaz_portal_session";
pub const TOKEN_TTL_MINUTES: i64 = 15;
pub const SESSION_IDLE_MINUTES: i64 = 30;
pub const SESSION_MAX_HOURS: i64 = 8;
pub const MAX_OTP_ATTEMPTS: i32 = 5;
pub const LOGIN_COOLDOWN_SECONDS: i64 = 60;
pub const MAX_LOGIN_REQUESTS_PER_HOUR: i64 = 5;
pub const PRIVACY_NOTICE_VERSION: &str = "2026-12-06";

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn normalize_email(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

pub fn email_hash(firm_id: i64, email: &str) -> String {
    sha256_hex(&format!("{firm_id}:{}", normalize_email(email)))
}

pub fn generate_token() -> String {
    let key = Encrypter::generate_key(Cipher::Aes256Gcm);
    hex::encode(key.as_bytes())
}

pub fn generate_otp_code() -> String {
    let key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let b = key.as_bytes();
    let num = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000;
    format!("{num:06}")
}

pub fn ct_eq_str(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

fn encrypt_optional(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

#[allow(clippy::too_many_arguments)]
pub async fn record_audit(
    firm_id: i64,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    actor_user_id: Option<i64>,
    action: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
    metadata: Value,
) -> laravel::Result<()> {
    let ip_address_encrypted = encrypt_optional(ip);
    let user_agent_encrypted = encrypt_optional(user_agent);
    create!(PortalAuditLog {
        firm_id,
        contact_id,
        legal_case_id,
        actor_user_id,
        action: action.to_string(),
        ip_address_encrypted,
        user_agent_encrypted,
        metadata,
    })
    .await?;
    Ok(())
}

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
        Some(mut acc) => {
            update!(acc {
                status: "convidado".to_string(),
                invited_by_id: Some(actor_user_id),
                invited_at: Some(now),
                suspended_at: None::<laravel::time::Timestamp>,
                revoked_at: None::<laravel::time::Timestamp>,
                legal_basis: "lgpd_7_v".to_string(),
                privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
            })
            .await?;
            acc
        }
        None => {
            create!(PortalAccess {
                firm_id: firm.id,
                contact_id: contact.id,
                status: "convidado".to_string(),
                invited_by_id: Some(actor_user_id),
                invited_at: Some(now),
                legal_basis: "lgpd_7_v".to_string(),
                privacy_notice_version: Some(PRIVACY_NOTICE_VERSION.to_string()),
            })
            .await?
        }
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

/// Requests a passwordless login (magic link + 6-digit OTP). Never reveals whether the email exists.
pub async fn request_login(
    firm: &Firm,
    email: &str,
    base_origin: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let normalized = normalize_email(email);
    if normalized.is_empty() {
        return Ok(());
    }

    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::anonymized_at.is_null() & Contact::email.is_not_null())
        .get()
        .await?;

    let Some(contact) = contacts
        .into_iter()
        .find(|c| c.email.as_deref().is_some_and(|e| normalize_email(e) == normalized))
    else {
        return Ok(());
    };

    let Some(access) = PortalAccess::find_for_contact(firm.id, contact.id).await? else {
        return Ok(());
    };
    if !access.is_login_allowed() {
        return Ok(());
    }

    let now = laravel::now().timestamp();
    let cooldown_cutoff = now - LOGIN_COOLDOWN_SECONDS.seconds();
    let recent_count = PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm.id)
                & PortalLoginToken::contact_id.eq(contact.id)
                & PortalLoginToken::created_at.ge(cooldown_cutoff),
        )
        .count()
        .await?;
    if recent_count > 0 {
        return Ok(());
    }

    let hour_cutoff = now - 1.hours();
    let hourly_count = PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm.id)
                & PortalLoginToken::contact_id.eq(contact.id)
                & PortalLoginToken::created_at.ge(hour_cutoff),
        )
        .count()
        .await?;
    if hourly_count >= MAX_LOGIN_REQUESTS_PER_HOUR {
        return Ok(());
    }

    let expires_at = now + TOKEN_TTL_MINUTES.minutes();
    let raw_magic = generate_token();
    let raw_otp = generate_otp_code();

    // Invalidate previous unused tokens for this contact.
    db::query!(
        "UPDATE portal_login_tokens SET consumed_at = {now}
         WHERE firm_id = {firm.id} AND contact_id = {contact.id} AND consumed_at IS NULL"
    )
    .update()
    .await?;

    create!(PortalLoginToken {
        firm_id: firm.id,
        contact_id: contact.id,
        email_hash: email_hash(firm.id, &normalized),
        magic_token_hash: sha256_hex(&raw_magic),
        otp_code_hash: sha256_hex(&raw_otp),
        attempt_count: 0,
        expires_at,
        consumed_at: None::<laravel::time::Timestamp>,
        created_at: now,
    })
    .await?;

    let origin = base_origin.trim_end_matches('/');
    let magic_url = format!("{origin}/portal/magic?token={raw_magic}");
    let mail_msg = PortalLoginCodeMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        magic_url,
        otp_code: raw_otp,
        ttl_minutes: TOKEN_TTL_MINUTES,
    };
    mail::to(normalized).send(mail_msg).await?;

    record_audit(
        firm.id,
        Some(contact.id),
        None,
        None,
        "portal.login.requested",
        ip,
        user_agent,
        json!({}),
    )
    .await?;

    Ok(())
}

/// Verifies a magic link token and returns a newly minted raw session token.
pub async fn verify_magic_token(
    firm: &Firm,
    raw_token: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let trimmed = raw_token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let token_hash = sha256_hex(trimmed);
    let Some(mut token) = PortalLoginToken::query()
        .filter(PortalLoginToken::firm_id.eq(firm.id) & PortalLoginToken::magic_token_hash.eq(&token_hash))
        .first()
        .await?
    else {
        return Ok(None);
    };

    if !ct_eq_str(&token.magic_token_hash, &token_hash) {
        return Ok(None);
    }

    let now = laravel::now().timestamp();
    if token.consumed_at.is_some() || token.expires_at < now {
        return Ok(None);
    }

    complete_login(firm, &mut token, ip, user_agent).await
}

/// Verifies an email + 6-digit OTP code and returns a newly minted raw session token.
pub async fn verify_otp_code(
    firm: &Firm,
    email: &str,
    code: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let normalized = normalize_email(email);
    let trimmed_code = code.trim();
    if normalized.is_empty() || trimmed_code.is_empty() {
        return Ok(None);
    }

    let e_hash = email_hash(firm.id, &normalized);
    let now = laravel::now().timestamp();
    let Some(mut token) = PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm.id)
                & PortalLoginToken::email_hash.eq(&e_hash)
                & PortalLoginToken::consumed_at.is_null(),
        )
        .order_by(PortalLoginToken::id.desc())
        .first()
        .await?
    else {
        return Ok(None);
    };

    if token.expires_at < now || token.attempt_count >= MAX_OTP_ATTEMPTS {
        return Ok(None);
    }

    let code_hash = sha256_hex(trimmed_code);
    if !ct_eq_str(&token.otp_code_hash, &code_hash) {
        let max_attempts = MAX_OTP_ATTEMPTS;
        let next_attempts: i32 = db::query!(
            "UPDATE portal_login_tokens
             SET attempt_count = attempt_count + 1,
                 consumed_at = CASE WHEN attempt_count + 1 >= {max_attempts} THEN {now} ELSE consumed_at END
             WHERE id = {token.id} AND firm_id = {firm.id} AND consumed_at IS NULL
             RETURNING attempt_count"
        )
        .scalar()
        .await?
        .unwrap_or(token.attempt_count + 1);
        record_audit(
            firm.id,
            Some(token.contact_id),
            None,
            None,
            "portal.login.failed_otp",
            ip,
            user_agent,
            json!({ "attempts": next_attempts }),
        )
        .await?;
        return Ok(None);
    }

    complete_login(firm, &mut token, ip, user_agent).await
}

async fn complete_login(
    firm: &Firm,
    token: &mut PortalLoginToken,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let now = laravel::now().timestamp();
    let Some(contact) = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::id.eq(token.contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
    else {
        return Ok(None);
    };

    let Some(mut access) = PortalAccess::find_for_contact(firm.id, contact.id).await? else {
        return Ok(None);
    };
    if !access.is_login_allowed() {
        return Ok(None);
    }

    // Single-use: consume atomically.
    let updated = db::query!(
        "UPDATE portal_login_tokens SET consumed_at = {now}
         WHERE id = {token.id} AND firm_id = {firm.id} AND consumed_at IS NULL"
    )
    .update()
    .await?;
    if updated == 0 {
        return Ok(None);
    }

    let activated_at = access.activated_at.or(Some(now));
    let privacy_acknowledged_at = access.privacy_acknowledged_at.or(Some(now));
    update!(access {
        status: "ativo".to_string(),
        activated_at: activated_at,
        privacy_acknowledged_at: privacy_acknowledged_at,
        last_login_at: Some(now),
    })
    .await?;

    let raw_session = generate_token();
    let session_hash = sha256_hex(&raw_session);
    create!(PortalSession {
        firm_id: firm.id,
        contact_id: contact.id,
        token_hash: session_hash,
        ip_address_encrypted: encrypt_optional(ip),
        user_agent_encrypted: encrypt_optional(user_agent),
        last_activity_at: now,
        expires_at: now + SESSION_MAX_HOURS.hours(),
        revoked_at: None::<laravel::time::Timestamp>,
    })
    .await?;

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

pub async fn notify_document_request(
    firm: &Firm,
    contact: &Contact,
    requirement: &mut DocumentRequirement,
    portal_url: &str,
) -> laravel::Result<()> {
    let Some(email) = contact.email.as_deref().map(normalize_email).filter(|e| !e.is_empty()) else {
        return Ok(());
    };
    let Some(access) = PortalAccess::find_for_contact(firm.id, contact.id).await? else {
        return Ok(());
    };
    if !access.is_login_allowed() {
        return Ok(());
    }
    let mail_msg = PortalDocumentRequestMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        document_label: requirement.label_encrypted.as_str().to_string(),
        portal_url: portal_url.to_string(),
    };
    mail::to(email).send(mail_msg).await?;
    update!(requirement {
        portal_notified_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

/// Daily retention sweep: cleans up expired/consumed tokens, expired/revoked sessions, and 5-year-old audit logs.
pub async fn sweep_expired() -> laravel::Result<(u64, u64, u64)> {
    let token_cutoff = laravel::now().timestamp() - 24.hours();
    let tokens_deleted = db::query!(
        "DELETE FROM portal_login_tokens
         WHERE expires_at < {token_cutoff} OR (consumed_at IS NOT NULL AND consumed_at < {token_cutoff})"
    )
    .delete()
    .await?;

    let sessions_deleted = db::query!(
        "DELETE FROM portal_sessions
         WHERE expires_at < {token_cutoff} OR (revoked_at IS NOT NULL AND revoked_at < {token_cutoff})"
    )
    .delete()
    .await?;

    let today = retention::today()?;
    let audit_cutoff = retention::cutoff(today);
    let audits_deleted = with_erasure(async || {
        db::query!(
            "DELETE FROM portal_audit_logs
             WHERE (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {audit_cutoff}"
        )
        .delete()
        .await
    })
    .await?;

    Ok((tokens_deleted, sessions_deleted, audits_deleted))
}

/// Scrubs/deletes portal data during CRM contact erasure or anonymization (under `actaz.crm_erasure = 'on'`).
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    erase_completely: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE portal_sessions SET revoked_at = COALESCE(revoked_at, {now}),
         ip_address_encrypted = NULL, user_agent_encrypted = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    db::query!("DELETE FROM portal_login_tokens WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM portal_accesses WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;

    if erase_completely {
        db::query!("DELETE FROM portal_audit_logs WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .delete()
            .await?;
    } else {
        db::query!(
            "UPDATE portal_audit_logs SET ip_address_encrypted = NULL, user_agent_encrypted = NULL
             WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
        )
        .update()
        .await?;
    }

    let encrypted_placeholder = crypt::encrypt_string(placeholder)?;
    db::query!(
        "UPDATE document_requirements
         SET portal_requested = false,
             portal_instruction_encrypted = CASE WHEN portal_instruction_encrypted IS NOT NULL THEN {encrypted_placeholder} ELSE NULL END,
             portal_client_message_encrypted = CASE WHEN portal_client_message_encrypted IS NOT NULL THEN {encrypted_placeholder} ELSE NULL END
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;

    Ok(())
}

/// Re-wraps encrypted portal columns after `APP_KEY` rotation (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = 0_u64;

    let mut sessions = PortalSession::query().get().await?;
    for s in &mut sessions {
        let stale_ip = s
            .ip_address_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key);
        let stale_ua = s
            .user_agent_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key);
        if !stale_ip && !stale_ua {
            continue;
        }
        let next_ip = s
            .ip_address_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        let next_ua = s
            .user_agent_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        db::query!(
            "UPDATE portal_sessions SET ip_address_encrypted = {next_ip}, user_agent_encrypted = {next_ua}
             WHERE firm_id = {s.firm_id} AND id = {s.id}"
        )
        .update()
        .await?;
        rotated += 1;
    }

    let audit_rows = db::transaction(async |tx| {
        let previous: Option<String> = tx
            .query("SELECT NULLIF(current_setting('actaz.portal_key_rotation', true), '')")
            .scalar()
            .await?;
        tx.query("SELECT set_config('actaz.portal_key_rotation', 'on', true)")
            .select_one()
            .await?;
        let mut count = 0_u64;
        let logs = PortalAuditLog::query().get().await?;
        for l in logs {
            let stale_ip = l.ip_address_encrypted.as_ref().is_some_and(Encrypted::uses_previous_key);
            let stale_ua = l.user_agent_encrypted.as_ref().is_some_and(Encrypted::uses_previous_key);
            if !stale_ip && !stale_ua {
                continue;
            }
            let next_ip = l.ip_address_encrypted.as_deref().map(crypt::encrypt_string).transpose()?;
            let next_ua = l.user_agent_encrypted.as_deref().map(crypt::encrypt_string).transpose()?;
            tx.query("UPDATE portal_audit_logs SET ip_address_encrypted = $1, user_agent_encrypted = $2 WHERE firm_id = $3 AND id = $4")
                .bind(next_ip)
                .bind(next_ua)
                .bind(l.firm_id)
                .bind(l.id)
                .update()
                .await?;
            count += 1;
        }
        let restore = previous.unwrap_or_default();
        tx.query("SELECT set_config('actaz.portal_key_rotation', $1, true)")
            .bind(restore)
            .select_one()
            .await?;
        Ok::<_, laravel::Error>(count)
    })
    .await?;
    rotated += audit_rows;

    #[derive(db::FromRow)]
    struct EncRow {
        id: i64,
        firm_id: i64,
        val: Option<Encrypted<String>>,
    }

    for r in db::query!("SELECT id, firm_id, portal_status_summary_encrypted AS val FROM legal_cases WHERE portal_status_summary_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE legal_cases SET portal_status_summary_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_summary_encrypted AS val FROM publications WHERE portal_summary_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE publications SET portal_summary_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_summary_draft_encrypted AS val FROM publications WHERE portal_summary_draft_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE publications SET portal_summary_draft_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_instruction_encrypted AS val FROM document_requirements WHERE portal_instruction_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE document_requirements SET portal_instruction_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_client_message_encrypted AS val FROM document_requirements WHERE portal_client_message_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE document_requirements SET portal_client_message_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    Ok(rotated)
}
