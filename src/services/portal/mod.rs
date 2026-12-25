//! Client portal authentication, visibility, auditing, retention, and erasure (#62, ADR 0058).

mod access;
mod document_requests;
mod invitation;
mod login;
mod login_tx;
mod maintenance;
mod session;

pub use access::{
    cancel_waiting_mails, disable_for_sealed_case, revoke_access, revoke_all_for_contact, suspend_access,
};
pub use document_requests::{
    OPEN_REQUEST_STATUSES, RequestNotice, notify_open_requests, withdraw_notice_without_requests,
};
pub use invitation::{Invitation, InvitationOutcome, invitation_mail_status, invite_contact};
pub use login::{email_opens_another_access, request_login, verify_magic_token, verify_otp_code};
pub(crate) use login_tx::end_access_of_old_email_tx;
pub use maintenance::{rotate_encrypted_fields, scrub_for_contact, sweep_expired};
pub use session::{AuthenticatedPortalClient, authenticate_session, logout_everywhere, logout_session};

use crate::models::PortalAuditLog;
use laravel::crypt::{Cipher, Encrypter};
use laravel::model::create;
use serde_json::Value;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const PORTAL_SESSION_COOKIE: &str = "actaz_portal_session";
pub const TOKEN_TTL_MINUTES: i64 = 15;
pub const SESSION_IDLE_MINUTES: i64 = 30;
pub const SESSION_MAX_HOURS: i64 = 8;
pub const MAX_OTP_ATTEMPTS: i32 = 5;
pub const LOGIN_COOLDOWN_SECONDS: i64 = 60;
pub const MAX_LOGIN_REQUESTS_PER_HOUR: u64 = 5;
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

/// Trimmed, or `None` when blank. The model column (`Encrypted<String>`) encrypts it on save.
fn trimmed_or_none(value: Option<&str>) -> Option<String> {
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
    let ip_address_encrypted = trimmed_or_none(ip);
    let user_agent_encrypted = trimmed_or_none(user_agent);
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
