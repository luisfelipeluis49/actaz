//! Electronic signature requests (#67, ADR 0068). A request sends one approved Vault document to a hosted signing
//! provider behind the `Signer` abstraction. Only a human member with `assinaturas.gerir` may create or send one.

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

pub const MANAGE_PERMISSION: &str = "assinaturas.gerir";

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_SENDING: &str = "sending";
pub const STATUS_SENT: &str = "sent";
pub const STATUS_SIGNED: &str = "signed";
pub const STATUS_REFUSED: &str = "refused";
pub const STATUS_CANCELLED: &str = "cancelled";
pub const STATUS_FAILED: &str = "failed";

pub const STATUSES: [&str; 7] = [
    STATUS_PENDING,
    STATUS_SENDING,
    STATUS_SENT,
    STATUS_SIGNED,
    STATUS_REFUSED,
    STATUS_CANCELLED,
    STATUS_FAILED,
];

/// Terminal requests accept no further transition; a replayed callback or action is a no-op or a 409.
pub fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        STATUS_SIGNED | STATUS_REFUSED | STATUS_CANCELLED | STATUS_FAILED
    )
}

pub const MAX_SIGNERS: usize = 10;

#[model]
pub struct SignatureRequest {
    pub id: i64,
    pub firm_id: i64,
    pub vault_document_id: Option<i64>,
    pub vault_version_number: i32,
    pub pre_sign_sha256: String,
    pub status: String,
    pub provider: Option<String>,
    #[serde(skip)]
    pub provider_ref: Option<String>,
    #[serde(skip)]
    pub callback_token_sha256: Option<String>,
    pub signed_sha256: Option<String>,
    pub signed_version_id: Option<i64>,
    pub created_by_user_id: Option<i64>,
    pub sent_by_user_id: Option<i64>,
    pub cancelled_by_user_id: Option<i64>,
    pub sent_at: Option<Timestamp>,
    pub signed_at: Option<Timestamp>,
    pub cancelled_at: Option<Timestamp>,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl SignatureRequest {
    pub fn is_terminal(&self) -> bool {
        is_terminal(&self.status)
    }
}

pub struct SignatureRequestPolicy;

#[policy]
impl SignatureRequestPolicy {
    /// Active firm members may open the Assinaturas page; rows are limited to the documents they may see.
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::query()
            .filter(
                FirmUser::user_id.eq(user.id)
                    & FirmUser::firm_id.eq(firm_id)
                    & FirmUser::active.eq(true)
                    & FirmUser::status.eq(crate::models::profile::MEMBER_STATUS_ACTIVE),
            )
            .exists()
            .await
            .unwrap_or(false)
    }

    /// Creating, sending, consulting and cancelling requests needs `assinaturas.gerir`.
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}
