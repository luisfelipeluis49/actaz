use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::jobs::DeliverMailOutbox;
use crate::mail::PortalLoginCodeMail;
use crate::models::{Contact, Firm, PortalAccess, PortalLoginToken, PortalSession};
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_LOGIN, NewOutboxMail};
use laravel::config::app::Environment;
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::queue;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::{
    LOGIN_COOLDOWN_SECONDS, MAX_LOGIN_REQUESTS_PER_HOUR, MAX_OTP_ATTEMPTS, SESSION_MAX_HOURS, TOKEN_TTL_MINUTES,
    ct_eq_str, email_hash, generate_otp_code, generate_token, normalize_email, record_audit, sha256_hex,
    trimmed_or_none,
};

const MIN_LOGIN_RESPONSE_MS: u64 = 150;

/// Requests a passwordless login (magic link + 6-digit OTP). Never reveals whether the email exists.
pub async fn request_login(
    firm: &Firm,
    email: &str,
    base_origin: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let started = Instant::now();
    let issued = try_issue_login(firm, email, base_origin, ip, user_agent).await?;
    if !issued {
        run_dummy_crypto_work()?;
    }
    enforce_timing_floor(started).await;
    Ok(())
}

async fn try_issue_login(
    firm: &Firm,
    email: &str,
    base_origin: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<bool> {
    let normalized = normalize_email(email);
    if normalized.is_empty() {
        return Ok(false);
    }
    let Some(contact) = find_loginable_contact(firm.id, &normalized).await? else {
        return Ok(false);
    };

    let now = laravel::now().timestamp();
    if login_throttled(firm.id, contact.id, now).await? {
        return Ok(false);
    }

    let inserted = issue_login_tokens_and_enqueue_mail(firm, &contact, &normalized, base_origin, now).await?;
    if inserted.is_some() {
        let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    }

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

    Ok(true)
}

/// Runs equivalent hash and encryption work on non-issuing branches to minimize timing differences.
fn run_dummy_crypto_work() -> laravel::Result<()> {
    let raw_magic = generate_token();
    let raw_otp = generate_otp_code();
    let _ = black_box(sha256_hex(&raw_magic));
    let _ = black_box(sha256_hex(&raw_otp));
    let _ = black_box(sha256_hex("0:dummy@invalid.local"));
    let _ = black_box(crypt::encrypt_string("dummy@invalid.local")?);
    let _ = black_box(crypt::encrypt_string("Acesso ao Portal do Cliente")?);
    let _ = black_box(crypt::encrypt_string(&raw_magic)?);
    Ok(())
}

async fn enforce_timing_floor(started: Instant) {
    if cfg!(test) || laravel::config().app.env == Environment::Testing {
        return;
    }
    let min_duration = Duration::from_millis(MIN_LOGIN_RESPONSE_MS);
    if let Some(remaining) = min_duration.checked_sub(started.elapsed()) {
        tokio::time::sleep(remaining).await;
    }
}

/// Finds the contact behind a normalized email, if their portal access currently allows logging in.
async fn find_loginable_contact(firm_id: i64, normalized: &str) -> laravel::Result<Option<Contact>> {
    let Some(index_email) = crate::models::contact_consent::normalize_email(normalized) else {
        return Ok(None);
    };
    let hit_ids = crate::services::contact_match_keys::lookup_db(
        firm_id,
        crate::support::blind_index::ContactMatchKind::Email,
        &index_email,
    )
    .await?;
    if hit_ids.is_empty() {
        return Ok(None);
    }
    let contacts = Contact::query()
        .filter(
            Contact::firm_id.eq(firm_id)
                & Contact::id.is_in(hit_ids)
                & Contact::anonymized_at.is_null()
                & Contact::email.is_not_null(),
        )
        .get()
        .await?;

    let Some(contact) = contacts
        .into_iter()
        .find(|c| c.email.as_deref().is_some_and(|e| normalize_email(e) == normalized))
    else {
        return Ok(None);
    };

    let Some(access) = PortalAccess::find_for_contact(firm_id, contact.id).await? else {
        return Ok(None);
    };
    if !access.is_login_allowed() {
        return Ok(None);
    }
    Ok(Some(contact))
}

/// True when a login was requested inside the cooldown window or the hourly cap is reached.
async fn login_throttled(firm_id: i64, contact_id: i64, now: Timestamp) -> laravel::Result<bool> {
    let cooldown_cutoff = now - LOGIN_COOLDOWN_SECONDS.seconds();
    let recent_count = PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm_id)
                & PortalLoginToken::contact_id.eq(contact_id)
                & PortalLoginToken::created_at.ge(cooldown_cutoff),
        )
        .count()
        .await?;
    if recent_count > 0 {
        return Ok(true);
    }

    let hour_cutoff = now - 1.hours();
    let hourly_count = PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm_id)
                & PortalLoginToken::contact_id.eq(contact_id)
                & PortalLoginToken::created_at.ge(hour_cutoff),
        )
        .count()
        .await?;
    Ok(hourly_count >= MAX_LOGIN_REQUESTS_PER_HOUR)
}

fn build_login_outbox_mail(
    firm: &Firm,
    contact: &Contact,
    normalized: &str,
    base_origin: &str,
    raw_magic: &str,
    raw_otp: &str,
) -> NewOutboxMail {
    let origin = base_origin.trim_end_matches('/');
    let mail_msg = PortalLoginCodeMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        magic_url: format!("{origin}/portal/magic?token={raw_magic}"),
        otp_code: raw_otp.to_owned(),
        ttl_minutes: TOKEN_TTL_MINUTES,
    };
    NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: normalized.to_owned(),
        subject: mail_msg.subject(),
        text_body: mail_msg.text_body(),
        category: CATEGORY_PORTAL_LOGIN.to_string(),
        dedupe_key: None,
    }
}

/// Atomically inserts a fresh login token (without burning existing unused tokens) and enqueues its outbox e-mail.
async fn issue_login_tokens_and_enqueue_mail(
    firm: &Firm,
    contact: &Contact,
    normalized: &str,
    base_origin: &str,
    now: Timestamp,
) -> laravel::Result<Option<i64>> {
    let expires_at = now + TOKEN_TTL_MINUTES.minutes();
    let raw_magic = generate_token();
    let raw_otp = generate_otp_code();
    let e_hash = email_hash(firm.id, normalized);
    let magic_hash = sha256_hex(&raw_magic);
    let otp_hash = sha256_hex(&raw_otp);
    let outbox_mail = build_login_outbox_mail(firm, contact, normalized, base_origin, &raw_magic, &raw_otp);
    let (firm_id, contact_id) = (firm.id, contact.id);

    db::transaction(async |tx| {
        tx.query(
            "INSERT INTO portal_login_tokens (
                firm_id, contact_id, email_hash, magic_token_hash, otp_code_hash,
                attempt_count, expires_at, consumed_at, created_at
             )
             VALUES ($1, $2, $3, $4, $5, 0, $6, NULL, $7)",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(e_hash)
        .bind(magic_hash)
        .bind(otp_hash)
        .bind(expires_at)
        .bind(now)
        .insert()
        .await?;
        mail_outbox::enqueue_in_tx(tx, outbox_mail).await
    })
    .await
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
    let open_tokens = find_open_otp_tokens(firm.id, &e_hash, now).await?;
    if open_tokens.is_empty() {
        return Ok(None);
    }

    let code_hash = sha256_hex(trimmed_code);
    let mut matched = None;
    for token in &open_tokens {
        if ct_eq_str(&token.otp_code_hash, &code_hash) && matched.is_none() {
            matched = Some(token.clone());
        }
    }

    let Some(mut token) = matched else {
        record_failed_otp_batch(firm, &open_tokens, now, ip, user_agent).await?;
        return Ok(None);
    };

    complete_login(firm, &mut token, ip, user_agent).await
}

async fn find_open_otp_tokens(firm_id: i64, e_hash: &str, now: Timestamp) -> laravel::Result<Vec<PortalLoginToken>> {
    PortalLoginToken::query()
        .filter(
            PortalLoginToken::firm_id.eq(firm_id)
                & PortalLoginToken::email_hash.eq(e_hash)
                & PortalLoginToken::consumed_at.is_null()
                & PortalLoginToken::expires_at.ge(now)
                & PortalLoginToken::attempt_count.lt(MAX_OTP_ATTEMPTS),
        )
        .order_by(PortalLoginToken::id.desc())
        .get()
        .await
}

/// Counts a wrong OTP attempt across all open tokens for the email, burning any that reach the cap.
async fn record_failed_otp_batch(
    firm: &Firm,
    tokens: &[PortalLoginToken],
    now: Timestamp,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let max_attempts = MAX_OTP_ATTEMPTS;
    let mut last_attempts = 1;
    for token in tokens {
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
        last_attempts = last_attempts.max(next_attempts);
    }
    record_audit(
        firm.id,
        Some(tokens[0].contact_id),
        None,
        None,
        "portal.login.failed_otp",
        ip,
        user_agent,
        json!({ "attempts": last_attempts }),
    )
    .await
}

async fn complete_login(
    firm: &Firm,
    token: &mut PortalLoginToken,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<Option<(Contact, String)>> {
    let now = laravel::now().timestamp();
    let Some((contact, access)) = load_login_subject(firm.id, token.contact_id).await? else {
        return Ok(None);
    };

    if !consume_token(firm, token, now).await? {
        return Ok(None);
    }
    invalidate_other_tokens(firm.id, contact.id, now).await?;
    activate_portal_access(access, now).await?;
    let raw_session = create_session(firm, &contact, now, ip, user_agent).await?;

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

async fn activate_portal_access(mut access: PortalAccess, now: Timestamp) -> laravel::Result<()> {
    let activated_at = access.activated_at.or(Some(now));
    let privacy_acknowledged_at = access.privacy_acknowledged_at.or(Some(now));
    update!(access {
        status: "ativo".to_string(),
        activated_at: activated_at,
        privacy_acknowledged_at: privacy_acknowledged_at,
        last_login_at: Some(now),
    })
    .await?;
    Ok(())
}

/// Invalidates remaining unused tokens for `contact_id` once a real login succeeds.
async fn invalidate_other_tokens(firm_id: i64, contact_id: i64, now: Timestamp) -> laravel::Result<()> {
    db::query!(
        "UPDATE portal_login_tokens SET consumed_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND consumed_at IS NULL"
    )
    .update()
    .await?;
    Ok(())
}

/// The contact and portal access behind a token, when both still allow logging in.
pub(super) async fn load_login_subject(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<(Contact, PortalAccess)>> {
    let Some(contact) = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
    else {
        return Ok(None);
    };

    let Some(access) = PortalAccess::find_for_contact(firm_id, contact.id).await? else {
        return Ok(None);
    };
    if !access.is_login_allowed() {
        return Ok(None);
    }
    Ok(Some((contact, access)))
}

/// Single-use: consumes the token atomically. Returns false when another request already used it.
async fn consume_token(firm: &Firm, token: &PortalLoginToken, now: Timestamp) -> laravel::Result<bool> {
    let updated = db::query!(
        "UPDATE portal_login_tokens SET consumed_at = {now}
         WHERE id = {token.id} AND firm_id = {firm.id} AND consumed_at IS NULL"
    )
    .update()
    .await?;
    Ok(updated != 0)
}

async fn create_session(
    firm: &Firm,
    contact: &Contact,
    now: Timestamp,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<String> {
    let raw_session = generate_token();
    let session_hash = sha256_hex(&raw_session);
    create!(PortalSession {
        firm_id: firm.id,
        contact_id: contact.id,
        token_hash: session_hash,
        ip_address_encrypted: trimmed_or_none(ip),
        user_agent_encrypted: trimmed_or_none(user_agent),
        last_activity_at: now,
        expires_at: now + SESSION_MAX_HOURS.hours(),
        revoked_at: None::<Timestamp>,
    })
    .await?;
    Ok(raw_session)
}
