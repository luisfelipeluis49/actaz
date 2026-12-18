use laravel::db;
use laravel::model::create;

use crate::models::FirmSecurityPolicy;

mod key_rotation;
mod login_lockout;
mod totp;

pub use key_rotation::rotate_encrypted_fields;
pub use login_lockout::{
    GLOBAL_SLOWDOWN_SECONDS, GLOBAL_SLOWDOWN_THRESHOLD, TwoFactorVerifyOutcome, check_login_locked,
    clear_login_attempts, email_hash, record_failed_login, verify_two_factor,
};
pub use totp::{
    compute_totp_code, generate_recovery_codes, generate_totp_secret, hash_recovery_code, totp_uri, verify_totp_code,
};

pub const MAX_LOGIN_ATTEMPTS: i32 = 5;
pub const LOGIN_LOCKOUT_MINUTES: i64 = 15;
pub const MAX_2FA_ATTEMPTS: i32 = 5;
pub const TWO_FACTOR_LOCKOUT_MINUTES: i64 = 15;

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
