use laravel::db;

use crate::models::FirmSecurityPolicy;

mod key_rotation;
mod login_lockout;
mod pending_login;
mod remembered;
mod reset_links;
mod totp;

pub use key_rotation::{record_rotation, rotate_encrypted_fields};
pub use login_lockout::{
    GLOBAL_SLOWDOWN_SECONDS, GLOBAL_SLOWDOWN_THRESHOLD, TwoFactorVerifyOutcome, check_login_locked,
    clear_login_attempts, clear_login_attempts_of_account, email_hash, record_failed_login, sweep_login_attempts,
    verify_two_factor,
};
pub use pending_login::{PENDING_PASSWORD, note_password, password_changed_since};
pub use remembered::{
    REMEMBERED_BY, a_firm_limits_sessions, is_signed_in, note_remember_token, outlived_its_remember_token,
};
pub use reset_links::end_reset_link;
pub use totp::{
    compute_totp_code, generate_recovery_codes, generate_totp_secret, hash_recovery_code, totp_uri, verify_totp_code,
};

pub const MAX_LOGIN_ATTEMPTS: i32 = 5;
pub const LOGIN_LOCKOUT_MINUTES: i64 = 15;
pub const MAX_2FA_ATTEMPTS: i32 = 5;
pub const TWO_FACTOR_LOCKOUT_MINUTES: i64 = 15;

/// Signs the user out on every other device: their stored sessions, and the remember cookies, which would sign in again
/// without the password and the second factor.
pub async fn revoke_other_sessions(user_id: i64, current_session_id: &str) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!("UPDATE users SET remember_token = NULL, updated_at = {now} WHERE id = {user_id}")
        .update()
        .await?;
    db::query!("DELETE FROM sessions WHERE user_id = {user_id} AND id != {current_session_id}")
        .delete()
        .await?;
    Ok(())
}

/// Signs the user out everywhere, also on the device in use and where a remember cookie is kept. A link to set a new
/// password ends as well: it would let somebody back in.
pub async fn end_all_sessions(user_id: i64) -> laravel::Result<()> {
    end_reset_link(user_id).await?;
    let now = laravel::now();
    db::query!("UPDATE users SET remember_token = NULL, updated_at = {now} WHERE id = {user_id}")
        .update()
        .await?;
    db::query!("DELETE FROM sessions WHERE user_id = {user_id}")
        .delete()
        .await?;
    Ok(())
}

/// Deletes the sessions that were idle for longer than `SESSION_LIFETIME`; returns how many.
///
/// laravel-rust does the same on 2 of 100 requests. This run is for the days without requests: a row holds the IP
/// address and browser of a person, also of a visitor who never signed in.
pub async fn sweep_expired_sessions() -> laravel::Result<u64> {
    let lifetime = *laravel::config().session.lifetime;
    let idle_since = laravel::now().timestamp().checked_sub(lifetime)?;
    db::query!("DELETE FROM sessions WHERE last_activity < {idle_since}")
        .delete()
        .await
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

/// The policy of the firm, with the defaults of the table when nobody saved one. Two people can open the page for the
/// first time at the same moment: the second one reads the row of the first.
pub async fn ensure_policy_row(firm_id: i64) -> laravel::Result<FirmSecurityPolicy> {
    if let Some(existing) = FirmSecurityPolicy::for_firm(firm_id).await? {
        return Ok(existing);
    }
    let now = laravel::now().timestamp();
    let deadline_text = crate::models::security_governance::DEFAULT_ANPD_DEADLINE_TEXT;
    db::query!(
        "INSERT INTO firm_security_policies (firm_id, anpd_notification_deadline_text, created_at, updated_at)
         VALUES ({firm_id}, {deadline_text}, {now}, {now})
         ON CONFLICT (firm_id) DO NOTHING"
    )
    .statement()
    .await?;
    FirmSecurityPolicy::for_firm(firm_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}
