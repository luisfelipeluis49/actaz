use laravel::auth::policy;
use laravel::model::{create, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const USE_CONNECTORS_PERMISSION: &str = "conectores.usar";
pub const PROVIDER_MICROSOFT_365: &str = "microsoft_365";
pub const STATUS_CONNECTED: &str = "connected";
pub const STATUS_RECONNECT_REQUIRED: &str = "reconnect_required";

pub const AUDIT_EVENT_CONNECT: &str = "connect";
pub const AUDIT_EVENT_DISCONNECT: &str = "disconnect";
pub const AUDIT_EVENT_REFRESH_FAILED: &str = "refresh_failed";
pub const AUDIT_EVENT_AGENT_SEARCH: &str = "agent_search";
pub const AUDIT_EVENT_IMPORT: &str = "import";

#[model]
pub struct ConnectorOAuthState {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub provider: String,
    #[serde(skip)]
    pub session_id_hash: String,
    #[serde(skip)]
    pub state_hash: String,
    #[serde(skip)]
    pub code_verifier_encrypted: LenientEncrypted<String>,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[model]
pub struct ConnectorConnection {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub provider: String,
    pub status: String,
    #[default]
    #[serde(skip)]
    pub account_label_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub access_token_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub refresh_token_encrypted: LenientEncrypted<String>,
    pub expires_at: Timestamp,
    pub scopes: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ConnectorConnection {
    pub fn has_readable_tokens(&self) -> bool {
        !self.access_token_encrypted.is_unreadable() && !self.refresh_token_encrypted.is_unreadable()
    }
}

#[model]
pub struct ConnectorAuditLog {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub provider: String,
    pub event: String,
    pub drive_id: Option<String>,
    pub item_id: Option<String>,
    pub etag: Option<String>,
    pub vault_document_id: Option<i64>,
    pub created_at: Timestamp,
}

impl ConnectorAuditLog {
    #[allow(clippy::too_many_arguments)]
    pub async fn record(
        firm_id: i64,
        user_id: i64,
        provider: &str,
        event: &str,
        drive_id: Option<String>,
        item_id: Option<String>,
        etag: Option<String>,
        vault_document_id: Option<i64>,
    ) -> laravel::Result<()> {
        create!(ConnectorAuditLog {
            firm_id,
            user_id,
            provider: provider.to_string(),
            event: event.to_string(),
            drive_id,
            item_id,
            etag,
            vault_document_id,
            created_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }
}

pub struct ConnectorPolicy;

#[policy]
impl ConnectorPolicy {
    pub async fn use_connectors(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, USE_CONNECTORS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn manage_connection(user: &User, connection: &ConnectorConnection, firm_id: i64) -> bool {
        connection.firm_id == firm_id && connection.user_id == user.id && Self::use_connectors(user, firm_id).await
    }
}
