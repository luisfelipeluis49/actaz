//! Process monitoring (#70, ADR 0073): a monitor follows one case's court movements through a commercial aggregator.
//! Movements are triaged by humans; they never create deadlines.

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const MANAGE_PERMISSION: &str = "monitoramento.gerir";

pub const MOVEMENT_NOVA: &str = "nova";
pub const MOVEMENT_LIDA: &str = "lida";
pub const MOVEMENT_TRIADA: &str = "triada";

pub const MOVEMENT_STATUSES: [&str; 3] = [MOVEMENT_NOVA, MOVEMENT_LIDA, MOVEMENT_TRIADA];

#[model]
pub struct ProcessMonitor {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    /// The CNJ digits, sealed with `APP_KEY` for every case so the sweep never reads a sealed case's text.
    #[serde(skip)]
    pub cnj_number_encrypted: LenientEncrypted<String>,
    pub tribunal: String,
    pub provider: String,
    pub active: bool,
    pub last_checked_at: Option<Timestamp>,
    /// A fixed reason code (`services::process_monitoring::error_label`), never provider text.
    pub last_error: Option<String>,
    pub consecutive_failures: i32,
    pub created_by_user_id: Option<i64>,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct ProcessMovement {
    pub id: i64,
    pub firm_id: i64,
    pub monitor_id: i64,
    pub source: String,
    pub source_movement_id: String,
    pub occurred_at: Timestamp,
    pub code: Option<String>,
    #[serde(skip)]
    pub description_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub raw_sha256: String,
    pub status: String,
    pub read_by_user_id: Option<i64>,
    pub triaged_by_user_id: Option<i64>,
    pub handled_at: Option<Timestamp>,
    pub revision: i64,
    pub created_at: Timestamp,
}

pub struct ProcessMonitorPolicy;

#[policy]
impl ProcessMonitorPolicy {
    /// Enabling and disabling monitoring, and the firm-wide status page, need `monitoramento.gerir`.
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}
