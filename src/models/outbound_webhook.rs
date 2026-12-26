use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const DELIVERY_STATUS_PENDING: &str = "pending";
pub const DELIVERY_STATUS_DELIVERED: &str = "delivered";
pub const DELIVERY_STATUS_FAILED: &str = "failed";

#[model(table = "outbound_webhooks")]
pub struct OutboundWebhook {
    pub id: i64,
    pub firm_id: i64,
    pub created_by_user_id: i64,
    pub name: String,
    pub url: String,
    pub events: serde_json::Value,
    #[serde(skip)]
    pub signing_secret_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub previous_secret_encrypted: LenientEncrypted<String>,
    pub previous_secret_expires_at: Option<Timestamp>,
    #[default]
    pub active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl OutboundWebhook {
    pub fn event_list(&self) -> Vec<String> {
        self.events
            .as_array()
            .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    pub fn subscribes_to(&self, event_name: &str) -> bool {
        self.events
            .as_array()
            .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(event_name)))
    }
}

#[model(table = "outbound_webhook_deliveries")]
pub struct OutboundWebhookDelivery {
    pub id: i64,
    pub firm_id: i64,
    pub webhook_id: i64,
    pub event_name: String,
    pub delivery_id: String,
    pub payload: serde_json::Value,
    #[default]
    pub status: String,
    #[default]
    pub attempts: i32,
    #[default]
    pub max_attempts: i32,
    pub next_attempt_at: Timestamp,
    pub last_http_status: Option<i32>,
    pub last_error: Option<String>,
    pub delivered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct OutboundWebhookPolicy;

#[policy]
impl OutboundWebhookPolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
    }
}
