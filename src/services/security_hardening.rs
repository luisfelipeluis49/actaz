use hmac::{Hmac, KeyInit, Mac};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::models::{
    BreakGlassRequest, FirmSecurityPolicy, LgpdGovernanceRecord, SecurityIncident, SecurityIncidentEvent, UserTwoFactor,
};
use crate::services::retention::with_erasure;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const RECOVERY_CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub const MAX_LOGIN_ATTEMPTS: i32 = 5;
pub const LOGIN_LOCKOUT_MINUTES: i64 = 15;
pub const MAX_2FA_ATTEMPTS: i32 = 5;
pub const TWO_FACTOR_LOCKOUT_MINUTES: i64 = 15;

pub fn generate_totp_secret() -> String {
    let mut bytes = [0u8; 20];
    fill_random_bytes(&mut bytes);
    base32_encode(&bytes)
}

pub fn totp_uri(email: &str, secret_b32: &str) -> String {
    let label = url_encode(email);
    format!("otpauth://totp/ActaZ:{label}?secret={secret_b32}&issuer=ActaZ&algorithm=SHA1&digits=6&period=30")
}

pub fn generate_recovery_codes() -> (Vec<String>, Vec<String>) {
    let mut codes = Vec::with_capacity(8);
    let mut hashes = Vec::with_capacity(8);
    let mut buf = [0u8; 8];
    for _ in 0..8 {
        fill_random_bytes(&mut buf);
        let mut raw = String::with_capacity(9);
        for (i, b) in buf.iter().enumerate() {
            if i == 4 {
                raw.push('-');
            }
            raw.push(RECOVERY_CHARSET[(*b as usize) % RECOVERY_CHARSET.len()] as char);
        }
        hashes.push(hash_recovery_code(&raw));
        codes.push(raw);
    }
    (codes, hashes)
}

pub fn hash_recovery_code(code: &str) -> String {
    let normalized: String = code
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let digest = Sha256::digest(normalized.as_bytes());
    hex::encode(digest)
}

pub fn compute_totp_code(secret_b32: &str, step: u64) -> Option<String> {
    let key = base32_decode(secret_b32)?;
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&key).ok()?;
    mac.update(&step.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = (hash[19] & 0x0f) as usize;
    let binary = ((u32::from(hash[offset]) & 0x7f) << 24)
        | (u32::from(hash[offset + 1]) << 16)
        | (u32::from(hash[offset + 2]) << 8)
        | u32::from(hash[offset + 3]);
    let otp = binary % 1_000_000;
    Some(format!("{otp:06}"))
}

pub fn verify_totp_code(secret_b32: &str, code: &str, now_secs: i64, last_used_step: Option<i64>) -> Option<i64> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let current_step = now_secs.div_euclid(30);
    for offset in [-1_i64, 0, 1] {
        let step = current_step + offset;
        if step < 0 {
            continue;
        }
        if last_used_step.is_some_and(|prev| step <= prev) {
            continue;
        }
        if let Some(expected) = compute_totp_code(secret_b32, step as u64)
            && bool::from(expected.as_bytes().ct_eq(trimmed.as_bytes()))
        {
            return Some(step);
        }
    }
    None
}

pub fn email_hash(email: &str) -> String {
    let normalized = email.trim().to_lowercase();
    hex::encode(Sha256::digest(normalized.as_bytes()))
}

/// Failures across every client IP for one e-mail before the login is slowed down (never locked): a stranger who
/// guesses a victim's address from elsewhere can only add a delay, not lock the real owner out.
pub const GLOBAL_SLOWDOWN_THRESHOLD: i32 = 20;
pub const GLOBAL_SLOWDOWN_SECONDS: u64 = 2;

/// Lock key of one (e-mail, client IP) pair. The hard lock applies to this pair only.
fn login_lock_key(email: &str, client_ip: &str) -> String {
    let normalized = email.trim().to_lowercase();
    hex::encode(Sha256::digest(format!("{normalized}|{}", client_ip.trim()).as_bytes()))
}

/// Counter key of an e-mail across all client IPs (slowdown only).
fn login_global_key(email: &str) -> String {
    let normalized = email.trim().to_lowercase();
    hex::encode(Sha256::digest(format!("global|{normalized}").as_bytes()))
}

/// Whether this client is locked out for this e-mail. When many failures from other clients pile up on the same
/// e-mail the call also waits briefly, which slows guessing without ever locking the account owner out.
pub async fn check_login_locked(email: &str, client_ip: &str) -> laravel::Result<Option<Timestamp>> {
    let global = login_global_key(email);
    let recent_global = db::query!(
        "SELECT failed_attempts FROM login_attempts
         WHERE email_hash = {global} AND last_failed_at > NOW() - INTERVAL '15 minutes'"
    )
    .scalar::<i32>()
    .await?
    .unwrap_or(0);
    if recent_global >= GLOBAL_SLOWDOWN_THRESHOLD {
        tokio::time::sleep(std::time::Duration::from_secs(GLOBAL_SLOWDOWN_SECONDS)).await;
    }

    let hash = login_lock_key(email, client_ip);
    let locked_until = db::query!(
        "SELECT locked_until FROM login_attempts
         WHERE email_hash = {hash} AND locked_until IS NOT NULL AND locked_until > NOW()
         LIMIT 1"
    )
    .scalar::<Timestamp>()
    .await?;
    Ok(locked_until)
}

/// Records a failed login. Returns whether this (e-mail, client IP) pair is now locked.
pub async fn record_failed_login(email: &str, client_ip: &str) -> laravel::Result<bool> {
    let hash = login_lock_key(email, client_ip);
    let locked = db::query!(
        "INSERT INTO login_attempts (email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
         VALUES ({hash}, 1, NULL, NOW(), NOW(), NOW())
         ON CONFLICT (email_hash) DO UPDATE SET
             failed_attempts = CASE
                 WHEN login_attempts.locked_until IS NOT NULL AND login_attempts.locked_until <= NOW() THEN 1
                 ELSE login_attempts.failed_attempts + 1
             END,
             locked_until = CASE
                 WHEN login_attempts.locked_until IS NOT NULL AND login_attempts.locked_until > NOW() THEN login_attempts.locked_until
                 WHEN (CASE WHEN login_attempts.locked_until IS NOT NULL AND login_attempts.locked_until <= NOW() THEN 1 ELSE login_attempts.failed_attempts + 1 END) >= 5
                     THEN NOW() + INTERVAL '15 minutes'
                 ELSE NULL
             END,
             last_failed_at = NOW(),
             updated_at = NOW()
         RETURNING (locked_until IS NOT NULL AND locked_until > NOW())"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);

    // The per-email counter never sets `locked_until`; it restarts when the last failure is older than the window.
    let global = login_global_key(email);
    db::query!(
        "INSERT INTO login_attempts (email_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
         VALUES ({global}, 1, NULL, NOW(), NOW(), NOW())
         ON CONFLICT (email_hash) DO UPDATE SET
             failed_attempts = CASE
                 WHEN login_attempts.last_failed_at IS NULL OR login_attempts.last_failed_at <= NOW() - INTERVAL '15 minutes' THEN 1
                 ELSE login_attempts.failed_attempts + 1
             END,
             last_failed_at = NOW(),
             updated_at = NOW()"
    )
    .update()
    .await?;
    Ok(locked)
}

/// Clears the (e-mail, client IP) lock after a successful login. The per-email slowdown counter ages out on its own.
pub async fn clear_login_attempts(email: &str, client_ip: &str) -> laravel::Result<()> {
    let hash = login_lock_key(email, client_ip);
    db::query!("DELETE FROM login_attempts WHERE email_hash = {hash}")
        .delete()
        .await?;
    Ok(())
}

pub enum TwoFactorVerifyOutcome {
    Verified,
    Invalid,
    Locked,
}

pub async fn verify_two_factor(
    user_id: i64,
    totp_code: Option<&str>,
    recovery_code: Option<&str>,
) -> laravel::Result<TwoFactorVerifyOutcome> {
    let now = laravel::now().timestamp();
    let now_secs = now.as_second();

    db::transaction(async |_| {
        let Some(mut row) = UserTwoFactor::query()
            .filter(UserTwoFactor::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(TwoFactorVerifyOutcome::Invalid);
        };

        if row.enabled_at.is_none() {
            return Ok(TwoFactorVerifyOutcome::Invalid);
        }

        if row.locked_until.is_some_and(|until| until.as_second() > now_secs) {
            return Ok(TwoFactorVerifyOutcome::Locked);
        }

        if let Some(code) = totp_code.map(str::trim).filter(|c| !c.is_empty())
            && let Some(step) = verify_totp_code(row.totp_secret_encrypted.as_str(), code, now_secs, row.last_used_step)
        {
            update!(row {
                failed_attempts: 0,
                locked_until: None,
                last_used_step: Some(step),
            })
            .await?;
            return Ok(TwoFactorVerifyOutcome::Verified);
        }

        if let Some(rec) = recovery_code.map(str::trim).filter(|c| !c.is_empty()) {
            let target_hash = hash_recovery_code(rec);
            let mut hashes: Vec<String> =
                serde_json::from_str(row.recovery_codes_hashes_encrypted.as_str()).unwrap_or_default();
            if let Some(pos) = hashes
                .iter()
                .position(|h| bool::from(h.as_bytes().ct_eq(target_hash.as_bytes())))
            {
                hashes.remove(pos);
                let updated_json = serde_json::to_string(&hashes).unwrap_or_else(|_| "[]".to_string());
                update!(row {
                    recovery_codes_hashes_encrypted: updated_json,
                    failed_attempts: 0,
                    locked_until: None::<Timestamp>,
                })
                .await?;
                return Ok(TwoFactorVerifyOutcome::Verified);
            }
        }

        let next_attempts = if row.locked_until.is_some_and(|until| until.as_second() <= now_secs) {
            1
        } else {
            row.failed_attempts + 1
        };
        let next_locked = if next_attempts >= MAX_2FA_ATTEMPTS {
            Some(Timestamp::from_second(now_secs + TWO_FACTOR_LOCKOUT_MINUTES * 60).unwrap_or(now))
        } else {
            None
        };
        update!(row {
            failed_attempts: next_attempts,
            locked_until: next_locked,
        })
        .await?;

        Ok(if next_locked.is_some() {
            TwoFactorVerifyOutcome::Locked
        } else {
            TwoFactorVerifyOutcome::Invalid
        })
    })
    .await
}

pub async fn revoke_other_sessions(user_id: i64, current_session_id: Option<&str>) -> laravel::Result<u64> {
    if let Some(sid) = current_session_id {
        db::query!("DELETE FROM sessions WHERE user_id = {user_id} AND id != {sid}")
            .delete()
            .await
    } else {
        db::query!("DELETE FROM sessions WHERE user_id = {user_id}")
            .delete()
            .await
    }
}

pub async fn validate_password_for_user_firms(user_id: i64, password: &str) -> laravel::Result<Result<(), String>> {
    let policies = db::query!(
        "SELECT fsp.min_password_length, fsp.require_password_complexity
         FROM firm_security_policies fsp
         JOIN firm_user fu ON fu.firm_id = fsp.firm_id
         WHERE fu.user_id = {user_id} AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL"
    )
    .select_as::<(i32, bool)>()
    .await?;

    let min_len = policies.iter().map(|(len, _)| *len).max().unwrap_or(8).max(8) as usize;
    let require_complexity = policies.iter().any(|(_, c)| *c);

    if password.chars().count() < min_len {
        return Ok(Err(format!("A senha deve ter pelo menos {min_len} caracteres.")));
    }
    if require_complexity {
        let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
        let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
        let has_digit = password.chars().any(|c| c.is_ascii_digit());
        if !(has_upper && has_lower && has_digit) {
            return Ok(Err(
                "A política do escritório exige letras maiúsculas, minúsculas e ao menos um número na senha."
                    .to_string(),
            ));
        }
    }
    Ok(Ok(()))
}

pub async fn is_admin_in_firm(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    let is_admin = db::query!(
        "SELECT 1 FROM firm_user fu
         JOIN profiles p ON p.id = fu.profile_id
         WHERE fu.firm_id = {firm_id} AND fu.user_id = {user_id}
           AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
           AND p.name = 'Administrator'
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?
    .is_some();
    Ok(is_admin)
}

pub async fn user_has_enabled_2fa(user_id: i64) -> laravel::Result<bool> {
    let has = db::query!("SELECT 1 FROM user_two_factor WHERE user_id = {user_id} AND enabled_at IS NOT NULL LIMIT 1")
        .scalar::<i32>()
        .await?
        .is_some();
    Ok(has)
}

pub async fn requires_two_factor_enrolment(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    let Some(policy) = FirmSecurityPolicy::for_firm(firm_id).await? else {
        return Ok(false);
    };
    if !policy.require_2fa_for_admins {
        return Ok(false);
    }
    if !is_admin_in_firm(user_id, firm_id).await? {
        return Ok(false);
    }
    Ok(!user_has_enabled_2fa(user_id).await?)
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = 0u64;

    let bg_rows = BreakGlassRequest::query().get().await?;
    for mut row in bg_rows {
        let stale = row.justification_encrypted.uses_previous_key()
            || row
                .decision_note_encrypted
                .as_ref()
                .is_some_and(|n| n.uses_previous_key());
        if !stale {
            continue;
        }
        let just = row.justification_encrypted.as_str().to_string();
        let note = row.decision_note_encrypted.as_ref().map(|n| n.as_str().to_string());
        update!(row {
            justification_encrypted: just,
            decision_note_encrypted: note,
        })
        .await?;
        rotated += 1;
    }

    let tfa_rows = UserTwoFactor::query().get().await?;
    for mut row in tfa_rows {
        let stale =
            row.totp_secret_encrypted.uses_previous_key() || row.recovery_codes_hashes_encrypted.uses_previous_key();
        if !stale {
            continue;
        }
        let secret = row.totp_secret_encrypted.as_str().to_string();
        let codes = row.recovery_codes_hashes_encrypted.as_str().to_string();
        update!(row {
            totp_secret_encrypted: secret,
            recovery_codes_hashes_encrypted: codes,
        })
        .await?;
        rotated += 1;
    }

    let inc_rows = SecurityIncident::query().get().await?;
    for mut row in inc_rows {
        if !row.containment_measures_encrypted.uses_previous_key() {
            continue;
        }
        let measures = row.containment_measures_encrypted.as_str().to_string();
        update!(row {
            containment_measures_encrypted: measures,
        })
        .await?;
        rotated += 1;
    }

    let event_rotated = with_erasure(async || {
        let mut count = 0u64;
        let rows = SecurityIncidentEvent::query()
            .filter(SecurityIncidentEvent::summary_encrypted.is_not_null())
            .get()
            .await?;
        for mut r in rows {
            if let Some(enc) = r.summary_encrypted.as_ref()
                && enc.uses_previous_key()
            {
                let text = enc.as_str().to_string();
                update!(r {
                    summary_encrypted: Some(text),
                })
                .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await?;
    rotated += event_rotated;

    let gov_rows = LgpdGovernanceRecord::query().get().await?;
    for mut row in gov_rows {
        if !row.notes_encrypted.as_ref().is_some_and(|n| n.uses_previous_key()) {
            continue;
        }
        let notes = row.notes_encrypted.as_ref().map(|n| n.as_str().to_string());
        update!(row { notes_encrypted: notes }).await?;
        rotated += 1;
    }

    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO firm_security_policies (firm_id, last_key_rotation_at, created_at, updated_at)
         SELECT id, {now}, {now}, {now} FROM firms
         ON CONFLICT (firm_id) DO UPDATE SET last_key_rotation_at = {now}, updated_at = {now}"
    )
    .statement()
    .await?;

    Ok(rotated)
}

pub async fn ensure_policy_row(firm_id: i64) -> laravel::Result<FirmSecurityPolicy> {
    if let Some(existing) = FirmSecurityPolicy::for_firm(firm_id).await? {
        return Ok(existing);
    }
    let now = laravel::now().timestamp();
    create!(FirmSecurityPolicy {
        firm_id,
        default_case_confidentiality_level: crate::models::LEVEL_CONFIDENCIAL.to_string(),
        default_vault_confidentiality_level: crate::models::LEVEL_NORMAL.to_string(),
        require_2fa_for_admins: false,
        min_password_length: 8,
        require_password_complexity: false,
        anpd_notification_deadline_text: crate::models::security_governance::DEFAULT_ANPD_DEADLINE_TEXT.to_string(),
        revision: 1,
        created_at: now,
        updated_at: now,
    })
    .await
}

fn fill_random_bytes(dest: &mut [u8]) {
    for chunk in dest.chunks_mut(16) {
        let bytes = uuid::Uuid::new_v4().into_bytes();
        let len = chunk.len();
        chunk.copy_from_slice(&bytes[..len]);
    }
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for &b in data {
        buffer = (buffer << 8) | u32::from(b);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for ch in input.trim().bytes() {
        if ch == b'=' || ch == b' ' || ch == b'-' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let val = BASE32_ALPHABET.iter().position(|&c| c == upper)? as u32;
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xff) as u8);
        }
    }
    Some(out)
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
