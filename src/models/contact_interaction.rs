use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{ContactPolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;

#[model]
pub struct ContactInteraction {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    pub author_user_id: Option<i64>,
    pub channel: Option<String>,
    #[default]
    pub entry_point: Option<String>,
    pub kind: String,
    pub direction: String,
    pub occurred_at: Timestamp,
    #[default]
    pub administrative: bool,
    #[default]
    #[serde(skip)]
    pub summary: LenientEncrypted<String>,
    pub summary_cleared_by_id: Option<i64>,
    pub corrects_interaction_id: Option<i64>,
    pub opportunity_id: Option<i64>,
}

pub struct ContactInteractionPolicy;

#[policy]
impl ContactInteractionPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        ContactPolicy::create(user, firm_id).await
    }
}
