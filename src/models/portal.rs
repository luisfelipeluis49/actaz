use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const MANAGE_PORTAL_PERMISSION: &str = "portal.gerir";

pub const PORTAL_ACCESS_STATUSES: [&str; 4] = ["convidado", "ativo", "suspenso", "revogado"];

#[model]
pub struct PortalAccess {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    pub status: String,
    pub invited_by_id: Option<i64>,
    pub invited_at: Option<Timestamp>,
    /// The e-mail of the last invitation in `mail_outbox`.
    #[serde(skip)]
    pub invitation_mail_id: Option<i64>,
    pub activated_at: Option<Timestamp>,
    pub suspended_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub last_login_at: Option<Timestamp>,
    #[default]
    pub legal_basis: String,
    pub privacy_notice_version: Option<String>,
    pub privacy_acknowledged_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl PortalAccess {
    pub async fn find_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::firm_id.eq(firm_id) & Self::contact_id.eq(contact_id))
            .first()
            .await
    }

    pub fn is_login_allowed(&self) -> bool {
        matches!(self.status.as_str(), "convidado" | "ativo")
    }
}

pub struct PortalAccessPolicy;

#[policy]
impl PortalAccessPolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_PORTAL_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

#[model]
pub struct PortalLoginToken {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    #[serde(skip)]
    pub email_hash: String,
    #[serde(skip)]
    pub magic_token_hash: String,
    #[serde(skip)]
    pub otp_code_hash: String,
    #[default]
    pub attempt_count: i32,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[model]
pub struct PortalSession {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    #[serde(skip)]
    pub token_hash: String,
    #[default]
    #[serde(skip)]
    pub ip_address_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub user_agent_encrypted: LenientEncrypted<String>,
    pub last_activity_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct PortalAuditLog {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub actor_user_id: Option<i64>,
    pub action: String,
    #[default]
    #[serde(skip)]
    pub ip_address_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub user_agent_encrypted: LenientEncrypted<String>,
    pub metadata: Value,
    pub created_at: Timestamp,
}
