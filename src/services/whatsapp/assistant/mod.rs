mod inbound;
mod intake;
mod kept_apart;
mod replies;
mod waiting;

pub use inbound::{claim_privacy_notice, handle_inbound};
pub use replies::{deterministic_fallback_message, deterministic_privacy_notice, flag_post_opt_out_inbound};
pub(crate) use waiting::{claim_window_answer, mark_waiting, release_window_answer};

use serde::{Deserialize, Serialize};

const MAX_ASSISTANT_TURNS_PER_HOUR: i32 = 20;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct IntakeState {
    name: Option<String>,
    subject: Option<String>,
    urgency: Option<String>,
    #[serde(default)]
    privacy_notice_sent: bool,
    #[serde(default)]
    privacy_notice_version: Option<String>,
    #[serde(default)]
    privacy_acknowledged: bool,
}

#[derive(Deserialize)]
struct KnownClientAiResponse {
    reply: String,
    #[serde(default)]
    handover: bool,
    #[serde(default = "default_confidence")]
    confidence: String,
}

#[derive(Deserialize)]
struct IntakeAiResponse {
    reply: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    urgency: Option<String>,
    #[serde(default)]
    handover: bool,
    #[serde(default = "default_confidence")]
    confidence: String,
}

fn default_confidence() -> String {
    "high".to_string()
}
