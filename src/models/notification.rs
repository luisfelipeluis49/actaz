use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const DELIVERY_IN_APP_ONLY: &str = "in_app_only";
pub const DELIVERY_EMAIL: &str = "email";
pub const DELIVERY_DAILY_DIGEST: &str = "daily_digest";

pub const DELIVERY_MODES: [&str; 3] = [DELIVERY_IN_APP_ONLY, DELIVERY_EMAIL, DELIVERY_DAILY_DIGEST];

pub const DEFAULT_SOFT_LEAD_DAYS: i32 = 3;
pub const DEFAULT_FATAL_LEAD_DAYS: i32 = 2;
pub const DEFAULT_HEARING_LEAD_HOURS: i32 = 24;

#[model]
pub struct NotificationPreference {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    #[default]
    pub delivery_mode: String,
    #[default]
    pub deadline_soft_lead_days: i32,
    #[default]
    pub deadline_fatal_lead_days: i32,
    #[default]
    pub hearing_lead_hours: i32,
    #[default]
    pub notify_publication_reviews: bool,
    #[default]
    pub notify_stagnation_alerts: bool,
    #[default]
    pub notify_deadline_workflow: bool,
    #[default]
    pub notify_deadline_reminders: bool,
    #[default]
    pub notify_calendar_proposals: bool,
    #[default]
    pub notify_hearings: bool,
    #[default]
    pub notify_client_activity: bool,
    pub updated_at: Timestamp,
}

pub struct NotificationPreferencePolicy;

#[policy]
impl NotificationPreferencePolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::active_in_firm(user.id, firm_id)
            .await
            .ok()
            .flatten()
            .is_some()
    }
}

#[model(table = "mail_outbox")]
pub struct MailOutbox {
    pub id: i64,
    pub firm_id: i64,
    pub recipient_user_id: Option<i64>,
    #[serde(skip)]
    pub recipient_email_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub subject_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub body_encrypted: LenientEncrypted<String>,
    pub category: String,
    pub dedupe_key: Option<String>,
    #[default]
    pub status: String,
    #[default]
    pub attempts: i32,
    #[default]
    pub max_attempts: i32,
    pub next_attempt_at: Timestamp,
    pub sent_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct MailOutboxPolicy;

#[policy]
impl MailOutboxPolicy {
    pub async fn view_failures(user: &User, firm_id: i64) -> bool {
        FirmUser::active_in_firm(user.id, firm_id)
            .await
            .ok()
            .flatten()
            .is_some()
    }
}
