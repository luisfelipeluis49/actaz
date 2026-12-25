use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::mail::PortalLoginCodeMail;
use crate::models::{Contact, Firm, PortalAccess, PortalLoginToken};
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_LOGIN, DeliverMailOutbox, NewOutboxMail};
use crate::support::validation::field_error;
use laravel::config::app::Environment;
use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::queue;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::login_tx::{complete_login, lock_address_tx};
use super::{
    LOGIN_COOLDOWN_SECONDS, MAX_LOGIN_REQUESTS_PER_HOUR, MAX_OTP_ATTEMPTS, TOKEN_TTL_MINUTES, ct_eq_str, email_hash,
    generate_otp_code, generate_token, normalize_email, record_audit, sha256_hex,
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
    ensure_login_can_leave()?;
    let started = Instant::now();
    let issued = try_issue_login(firm, email, base_origin, ip, user_agent).await?;
    if !issued {
        run_dummy_crypto_work()?;
    }
    enforce_timing_floor(started).await;
    if issued {
        let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    }
    Ok(())
}

/// Refuses a login whose secret link and code would end in the log of a production server. It asks nothing about the
/// address, so the answer does not reveal who is a client.
fn ensure_login_can_leave() -> laravel::Result<()> {
    if mail_goes_to_the_log(&laravel::config()) {
        return Err(field_error(
            "email",
            "O envio de e-mails ainda não está configurado neste portal. Fale com o escritório.",
        ));
    }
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

    Ok(inserted.is_some())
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

/// The one contact whose portal access allows a login with this e-mail. Contacts without access do not stand in its way.
/// When several contacts have access with the same address, the login opens none of them: the address does not say who is
/// asking, and a guess could open the portal of somebody else. The audit log tells the firm.
async fn find_loginable_contact(firm_id: i64, normalized: &str) -> laravel::Result<Option<Contact>> {
    let mut contacts = loginable_contacts(firm_id, normalized).await?;
    if contacts.len() > 1 {
        for contact in &contacts {
            let details = json!({ "contacts": contacts.len() });
            let action = "portal.login.shared_email";
            record_audit(firm_id, Some(contact.id), None, None, action, None, None, details).await?;
        }
        return Ok(None);
    }
    Ok(contacts.pop())
}

/// Whether another contact already logs in with this address.
pub async fn email_opens_another_access(firm_id: i64, contact_id: i64, email: &str) -> laravel::Result<bool> {
    let contacts = loginable_contacts(firm_id, &normalize_email(email)).await?;
    Ok(contacts.iter().any(|contact| contact.id != contact_id))
}

async fn loginable_contacts(firm_id: i64, normalized: &str) -> laravel::Result<Vec<Contact>> {
    let Some(index_email) = crate::models::contact_consent::normalize_email(normalized) else {
        return Ok(Vec::new());
    };
    let hit_ids = crate::services::contact_match_keys::lookup_db(
        firm_id,
        crate::support::blind_index::ContactMatchKind::Email,
        &index_email,
    )
    .await?;
    if hit_ids.is_empty() {
        return Ok(Vec::new());
    }
    let contacts = Contact::query()
        .filter(
            Contact::firm_id.eq(firm_id)
                & Contact::id.is_in(hit_ids)
                & Contact::anonymized_at.is_null()
                & Contact::email.is_not_null(),
        )
        .order_by(Contact::id.asc())
        .get()
        .await?;
    let mut loginable = Vec::new();
    for contact in contacts {
        let same = contact
            .email
            .as_deref()
            .is_some_and(|email| normalize_email(email) == normalized);
        let access = PortalAccess::find_for_contact(firm_id, contact.id).await?;
        if same && access.is_some_and(|access| access.is_login_allowed()) {
            loginable.push(contact);
        }
    }
    Ok(loginable)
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
    let raw_magic = generate_token();
    let raw_otp = generate_otp_code();
    let hashes = [
        email_hash(firm.id, normalized),
        sha256_hex(&raw_magic),
        sha256_hex(&raw_otp),
    ];
    let outbox_mail = build_login_outbox_mail(firm, contact, normalized, base_origin, &raw_magic, &raw_otp);
    let ids = (firm.id, contact.id);

    db::transaction(async |tx| {
        // The address and the access were found before this transaction and may have changed since.
        if lock_address_tx(tx, ids, &hashes[0]).await?.is_none() {
            return Ok(None);
        }
        insert_token_tx(tx, ids, &hashes, now).await?;
        mail_outbox::enqueue_for_contact(outbox_mail, contact.id, now).await
    })
    .await
}

async fn insert_token_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    [email_hash, magic_hash, otp_hash]: &[String; 3],
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO portal_login_tokens (
            firm_id, contact_id, email_hash, magic_token_hash, otp_code_hash,
            attempt_count, expires_at, consumed_at, created_at
         )
         VALUES ($1, $2, $3, $4, $5, 0, $6, NULL, $7)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(email_hash.as_str())
    .bind(magic_hash.as_str())
    .bind(otp_hash.as_str())
    .bind(now + TOKEN_TTL_MINUTES.minutes())
    .bind(now)
    .insert()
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

/// Counts a wrong OTP attempt across all open tokens without burning `consumed_at` (preserves magic links).
async fn record_failed_otp_batch(
    firm: &Firm,
    tokens: &[PortalLoginToken],
    _now: Timestamp,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> laravel::Result<()> {
    let mut last_attempts = 1;
    for token in tokens {
        let next_attempts: i32 = db::query!(
            "UPDATE portal_login_tokens
             SET attempt_count = attempt_count + 1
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
