pub mod inbox;
pub mod matching;

mod cap;
mod consent;
mod new_matter;
mod pipeline;
mod resolve;
mod typed;

pub use consent::{
    export_for_contact, is_whatsapp_opted_out, load_consent_state, mirror_whatsapp_opt_in, mirror_whatsapp_opt_out,
    record_whatsapp_opt_in_regrant, scrub_for_contact, scrub_for_contact_in,
};
pub(crate) use consent::{
    is_whatsapp_opted_out_tx, mirror_whatsapp_opt_in_tx, mirror_whatsapp_opt_out_tx, record_whatsapp_opt_in_regrant_tx,
};
pub use pipeline::capture;
pub use typed::{TypedCapture, capture_typed};

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::services::contact_intake::ConsentChoices;

/// Default maximum captures per firm, channel, source (IP/sender), and hour.
pub const DEFAULT_HOURLY_CONTACT_CAP: i32 = 30;
/// Default ceiling across all sources for one firm, channel, and hour.
pub const DEFAULT_FIRM_HOURLY_CAP: i32 = 500;

#[derive(Deserialize)]
struct ConsentTexts {
    version: String,
    service_sensitive_data: String,
    newsletter: String,
}

fn consent_texts() -> &'static ConsentTexts {
    static TEXTS: OnceLock<ConsentTexts> = OnceLock::new();
    TEXTS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../resources/consent/2026-12-04.v1.json"))
            .expect("the bundled consent text must be valid")
    })
}

pub fn consent_text_version() -> &'static str {
    &consent_texts().version
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureChannel {
    Manual,
    WebsiteForm,
    WebsiteChatbot,
    Whatsapp,
    ClientPortal,
}

impl CaptureChannel {
    pub const ALL: [Self; 5] = [
        Self::Manual,
        Self::WebsiteForm,
        Self::WebsiteChatbot,
        Self::Whatsapp,
        Self::ClientPortal,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::WebsiteForm => "website_form",
            Self::WebsiteChatbot => "website_chatbot",
            Self::Whatsapp => "whatsapp",
            Self::ClientPortal => "client_portal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ch| ch.key() == value)
    }

    fn is_public_capture(self) -> bool {
        matches!(self, Self::WebsiteForm | Self::WebsiteChatbot | Self::Whatsapp)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchedBy {
    Email,
    Phone,
    Document,
    ContactId,
}

impl MatchedBy {
    pub fn key(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Document => "document",
            Self::ContactId => "contact_id",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "email" => Some(Self::Email),
            "phone" => Some(Self::Phone),
            "document" => Some(Self::Document),
            "contact_id" => Some(Self::ContactId),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CaptureSender {
    pub contact_id: Option<i64>,
    pub name: Option<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub phone: Option<String>,
    pub phone_verified: bool,
    pub document: Option<String>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

pub struct CapturePayload {
    pub entry_point: Option<String>,
    pub external_id: Option<String>,
    pub practice_area: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub interaction_kind: Option<String>,
    pub record_interaction_on_match: bool,
    pub privacy_acknowledged: bool,
    pub consents: ConsentChoices,
    pub consent_channel: Option<String>,
    pub actor_user_id: Option<i64>,
    /// The existing contact that a member chose for a new matter (`manual` only, #519). Without a choice a manual entry
    /// is a new contact, marked as a possible duplicate when the firm knows the e-mail or the phone.
    pub existing_contact_id: Option<i64>,
    pub whatsapp_thread_id: Option<i64>,
    pub whatsapp_opt_in: Option<bool>,
    pub portal_requirement_id: Option<i64>,
    pub needs_human_reply: bool,
    pub hourly_contact_cap: Option<i32>,
    pub firm_hourly_cap: Option<i32>,
}

impl Default for CapturePayload {
    fn default() -> Self {
        Self {
            entry_point: None,
            external_id: None,
            practice_area: None,
            subject: None,
            description: None,
            interaction_kind: None,
            record_interaction_on_match: true,
            privacy_acknowledged: false,
            consents: ConsentChoices {
                sensitive_data: false,
                newsletter: false,
                text_version: None,
            },
            consent_channel: None,
            actor_user_id: None,
            existing_contact_id: None,
            whatsapp_thread_id: None,
            whatsapp_opt_in: None,
            portal_requirement_id: None,
            needs_human_reply: false,
            hourly_contact_cap: None,
            firm_hourly_cap: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsentState {
    pub privacy_acknowledged: bool,
    pub service_sensitive_data: bool,
    pub newsletter: bool,
    pub whatsapp_messaging: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct CaptureOutcome {
    pub entry_id: i64,
    pub contact_id: i64,
    pub interaction_id: Option<i64>,
    pub created_contact: bool,
    pub dropped_by_cap: bool,
    pub matched_by: Option<MatchedBy>,
    pub potential_duplicate: bool,
    pub duplicate_candidate_ids: Vec<i64>,
    pub consent_state: ConsentState,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedCaptureEntry {
    pub id: i64,
    pub channel: String,
    pub entry_point: Option<String>,
    pub status: String,
    pub potential_duplicate: bool,
    pub needs_human_reply: bool,
    pub matched_by: Option<String>,
    pub captured_at: i64,
}
