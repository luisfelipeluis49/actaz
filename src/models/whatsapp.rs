use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

pub const MANAGE_WHATSAPP_PERMISSION: &str = "whatsapp.gerir";

#[model]
pub struct WhatsappConnection {
    pub id: i64,
    pub firm_id: i64,
    pub waba_id: String,
    pub phone_number_id: String,
    pub display_phone_number: Option<String>,
    #[serde(skip)]
    pub access_token_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub verify_token_encrypted: LenientEncrypted<String>,
    #[default]
    pub status: String,
    #[default]
    pub revision: i64,
    pub configured_by_user_id: Option<i64>,
    pub configured_at: Option<Timestamp>,
    pub last_webhook_at: Option<Timestamp>,
    pub last_error_code: Option<String>,
    /// Meta confirmed, with the saved token, that the number belongs to the saved account.
    pub number_verified_at: Option<Timestamp>,
    pub subscribed_at: Option<Timestamp>,
    pub checked_at: Option<Timestamp>,
    /// A message arrived without a phone number and could not be recorded.
    pub unreadable_message_at: Option<Timestamp>,
    pub verified_name: Option<String>,
    pub meta_display_phone: Option<String>,
    pub app_name: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl WhatsappConnection {
    /// The token of the System User, `None` when there is none.
    pub fn read_access_token(&self) -> Result<Option<&str>, Unreadable> {
        filled(&self.access_token_encrypted, self.id)
    }

    pub fn read_verify_token(&self) -> Result<Option<&str>, Unreadable> {
        filled(&self.verify_token_encrypted, self.id)
    }

    /// The token to send with, only while the connection is up. A token that no key opens is no connection (#519).
    pub fn live_token(&self) -> Option<&str> {
        let token = self.read_access_token().ok().flatten()?;
        (self.status == "connected").then_some(token)
    }

    /// For the client that sends: it compares this word only when Meta asks, and an empty one matches nothing.
    pub fn verify_token_or_empty(&self) -> &str {
        self.read_verify_token().ok().flatten().unwrap_or_default()
    }
}

fn filled(token: &LenientEncrypted<String>, id: i64) -> Result<Option<&str>, Unreadable> {
    let token = token.read("whatsapp_connections", id)?;
    Ok(token.map(String::as_str).filter(|token| !token.is_empty()))
}

#[model]
pub struct WhatsappWebhookEvent {
    pub id: i64,
    pub firm_id: i64,
    pub wamid: String,
    pub phone_number_id: String,
    pub phone_hash: Option<String>,
    #[serde(skip)]
    pub payload_encrypted: Encrypted<String>,
    pub event_timestamp: Timestamp,
    #[default]
    pub status: String,
    #[default]
    pub attempts: i32,
    pub last_error: Option<String>,
    pub processed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct WhatsappThread {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub phone_hash: String,
    #[serde(skip)]
    pub phone_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub contact_name_encrypted: Option<Encrypted<String>>,
    pub opted_in_at: Option<Timestamp>,
    pub opted_out_at: Option<Timestamp>,
    pub window_expires_at: Option<Timestamp>,
    pub last_inbound_at: Option<Timestamp>,
    pub last_message_at: Option<Timestamp>,
    #[default]
    pub needs_human_attention: bool,
    #[serde(skip)]
    pub ai_intake_state_encrypted: Option<Encrypted<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl WhatsappThread {
    pub fn is_opted_out(&self) -> bool {
        match (self.opted_out_at.as_ref(), self.opted_in_at.as_ref()) {
            (Some(out_at), Some(in_at)) => out_at >= in_at,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    pub fn is_opted_in(&self) -> bool {
        self.opted_in_at.is_some() && !self.is_opted_out()
    }

    pub fn is_window_open(&self, now: Timestamp) -> bool {
        self.window_expires_at.as_ref().is_some_and(|exp| exp > &now)
    }
}

#[model]
pub struct WhatsappMessage {
    pub id: i64,
    pub firm_id: i64,
    pub thread_id: i64,
    pub contact_id: Option<i64>,
    pub wamid: Option<String>,
    pub direction: String,
    #[default]
    pub message_type: String,
    pub sender_kind: String,
    pub sender_user_id: Option<i64>,
    #[serde(skip)]
    pub body_encrypted: Encrypted<String>,
    pub template_name: Option<String>,
    pub window_expires_at: Option<Timestamp>,
    pub event_timestamp: Timestamp,
    #[default]
    pub delivery_status: String,
    pub error_code: Option<String>,
    pub vault_document_id: Option<i64>,
    pub media_mime_type: Option<String>,
    pub media_status: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct WhatsappPolicy;

#[policy]
impl WhatsappPolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_WHATSAPP_PERMISSION)
            .await
            .unwrap_or(false)
    }
}
