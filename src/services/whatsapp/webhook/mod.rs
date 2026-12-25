mod media;
mod process;
mod receive;

pub use media::UNNAMED_MEDIA_TITLE;
pub use process::{
    claim_event_by_id, claim_next_queued_event, is_opt_out_keyword, process_pending_for_firm, reclaim_stuck_events,
};
pub use receive::{
    contact_whatsapp_phone, normalize_whatsapp_phone, phone_hash_for_firm, receive_webhook, sender_phone_for_contact,
    sender_whatsapp_phone, verify_challenge, verify_signature,
};

use serde::{Deserialize, Serialize};

const WINDOW_SECONDS: i64 = 24 * 60 * 60;
const STUCK_PROCESSING_SECONDS: i64 = 10 * 60;
pub const MAX_WEBHOOK_ATTEMPTS: i32 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct NormalizedWebhookMessage {
    wamid: String,
    pub(crate) from: String,
    timestamp: i64,
    message_type: String,
    body: String,
    profile_name: Option<String>,
    #[serde(default)]
    pub(crate) media_id: Option<String>,
    #[serde(default)]
    pub(crate) media_mime_type: Option<String>,
    #[serde(default)]
    pub(crate) media_filename: Option<String>,
    #[serde(default)]
    pub(crate) media_caption: Option<String>,
}
