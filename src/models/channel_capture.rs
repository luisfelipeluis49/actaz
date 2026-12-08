use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::models::{ContactPolicy, User};

#[model]
pub struct ChannelCaptureEntry {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    pub interaction_id: Option<i64>,
    pub channel: String,
    pub entry_point: Option<String>,
    pub external_id: Option<String>,
    pub whatsapp_thread_id: Option<i64>,
    pub portal_requirement_id: Option<i64>,
    #[default]
    pub status: String,
    pub assigned_user_id: Option<i64>,
    pub assigned_by_user_id: Option<i64>,
    pub assigned_at: Option<Timestamp>,
    pub handled_by_user_id: Option<i64>,
    pub handled_at: Option<Timestamp>,
    #[default]
    pub potential_duplicate: bool,
    #[default]
    pub duplicate_candidate_ids: Value,
    #[default]
    pub needs_human_reply: bool,
    pub matched_by: Option<String>,
    #[default]
    pub revision: i64,
    pub captured_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct ChannelCaptureEntryPolicy;

#[policy]
impl ChannelCaptureEntryPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    pub async fn view(user: &User, entry: &ChannelCaptureEntry) -> bool {
        ContactPolicy::view_any(user, entry.firm_id).await
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        ContactPolicy::create(user, firm_id).await
    }
}
