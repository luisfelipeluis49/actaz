use laravel::db;
use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::{MAX_2FA_ATTEMPTS, TWO_FACTOR_LOCKOUT_MINUTES, hash_recovery_code, verify_totp_code};
use crate::models::UserTwoFactor;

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
    let account = email_hash(email);
    let locked = db::query!(
        "INSERT INTO login_attempts (email_hash, account_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
         VALUES ({hash}, {account}, 1, NULL, NOW(), NOW(), NOW())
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
             account_hash = EXCLUDED.account_hash,
             last_failed_at = NOW(),
             updated_at = NOW()
         RETURNING (locked_until IS NOT NULL AND locked_until > NOW())"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);

    bump_email_counter(email).await?;
    Ok(locked)
}

/// The per-email counter never sets `locked_until`; it restarts when the last failure is older than the window.
async fn bump_email_counter(email: &str) -> laravel::Result<()> {
    let global = login_global_key(email);
    let account = email_hash(email);
    db::query!(
        "INSERT INTO login_attempts (email_hash, account_hash, failed_attempts, locked_until, last_failed_at, created_at, updated_at)
         VALUES ({global}, {account}, 1, NULL, NOW(), NOW(), NOW())
         ON CONFLICT (email_hash) DO UPDATE SET
             failed_attempts = CASE
                 WHEN login_attempts.last_failed_at IS NULL OR login_attempts.last_failed_at <= NOW() - INTERVAL '15 minutes' THEN 1
                 ELSE login_attempts.failed_attempts + 1
             END,
             account_hash = EXCLUDED.account_hash,
             last_failed_at = NOW(),
             updated_at = NOW()"
    )
    .update()
    .await?;
    Ok(())
}

/// Clears the (e-mail, client IP) lock after a successful login. The per-email slowdown counter ages out on its own.
pub async fn clear_login_attempts(email: &str, client_ip: &str) -> laravel::Result<()> {
    let hash = login_lock_key(email, client_ip);
    db::query!("DELETE FROM login_attempts WHERE email_hash = {hash}")
        .delete()
        .await?;
    Ok(())
}

/// Clears every counter of the account, whichever client failed. Only after the person proved that the mailbox is theirs:
/// they often open the link on another device than the locked one.
pub async fn clear_login_attempts_of_account(email: &str) -> laravel::Result<()> {
    let account = email_hash(email);
    db::query!("DELETE FROM login_attempts WHERE account_hash = {account}")
        .delete()
        .await?;
    Ok(())
}

/// Deletes the counters whose last failure is a day old; returns how many. A lock and a slowdown end after 15 minutes.
pub async fn sweep_login_attempts() -> laravel::Result<u64> {
    let cutoff = laravel::now().timestamp() - 24.hours();
    db::query!("DELETE FROM login_attempts WHERE COALESCE(last_failed_at, updated_at) < {cutoff}")
        .delete()
        .await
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

        let accepted =
            accept_totp(&mut row, totp_code, now_secs).await? || accept_recovery(&mut row, recovery_code).await?;
        if accepted {
            return Ok(TwoFactorVerifyOutcome::Verified);
        }
        record_failed_two_factor(row, now, now_secs).await
    })
    .await
}

/// A valid, unused TOTP code resets the counters and records its step.
async fn accept_totp(row: &mut UserTwoFactor, totp_code: Option<&str>, now_secs: i64) -> laravel::Result<bool> {
    let Some(code) = totp_code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(false);
    };
    let Some(step) = verify_totp_code(row.totp_secret_encrypted.as_str(), code, now_secs, row.last_used_step) else {
        return Ok(false);
    };
    update!(row {
        failed_attempts: 0,
        locked_until: None,
        last_used_step: Some(step),
    })
    .await?;
    Ok(true)
}

/// A valid recovery code is consumed and resets the counters.
async fn accept_recovery(row: &mut UserTwoFactor, recovery_code: Option<&str>) -> laravel::Result<bool> {
    let Some(rec) = recovery_code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(false);
    };
    let target_hash = hash_recovery_code(rec);
    let mut hashes: Vec<String> =
        serde_json::from_str(row.recovery_codes_hashes_encrypted.as_str()).unwrap_or_default();
    let Some(pos) = hashes
        .iter()
        .position(|h| bool::from(h.as_bytes().ct_eq(target_hash.as_bytes())))
    else {
        return Ok(false);
    };
    hashes.remove(pos);
    let updated_json = serde_json::to_string(&hashes).unwrap_or_else(|_| "[]".to_string());
    update!(row {
        recovery_codes_hashes_encrypted: updated_json,
        failed_attempts: 0,
        locked_until: None::<Timestamp>,
    })
    .await?;
    Ok(true)
}

async fn record_failed_two_factor(
    mut row: UserTwoFactor,
    now: Timestamp,
    now_secs: i64,
) -> laravel::Result<TwoFactorVerifyOutcome> {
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
}
