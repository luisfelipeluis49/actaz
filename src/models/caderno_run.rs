use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil::Date};

use crate::models::{FirmUser, User};

/// Audit row of one caderno reconciliation for one firm (#89, ADR 0016 decision 3). Counts only.
#[model]
pub struct CadernoRun {
    pub id: i64,
    pub firm_id: i64,
    pub tribunal: String,
    pub caderno_date: Date,
    pub caderno_version: Option<i32>,
    /// One of [`RUN_STATUSES`].
    pub status: String,
    #[default]
    pub items_scanned: i64,
    #[default]
    pub items_matched: i32,
    #[default]
    pub matched_by_cnj: i32,
    #[default]
    pub matched_by_oab: i32,
    /// Matched items the targeted queries (#27) had already stored.
    #[default]
    pub items_already_imported: i32,
    /// Matched items the targeted queries missed, imported now.
    #[default]
    pub items_missed: i32,
    #[default]
    pub bytes: i64,
    #[default]
    pub duration_ms: i64,
    pub hash_ok: Option<bool>,
    /// A fixed reason, never a URL or content.
    pub error: Option<String>,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub const RUN_OK: &str = "ok";
/// The tribunal published nothing that day.
pub const RUN_EMPTY: &str = "empty";
/// The file's SHA-256 differs from the metadata: nothing was imported.
pub const RUN_HASH_MISMATCH: &str = "hash_mismatch";
pub const RUN_FAILED: &str = "failed";
pub const RUN_STATUSES: &[&str] = &[RUN_OK, RUN_EMPTY, RUN_HASH_MISMATCH, RUN_FAILED];

pub struct CadernoRunPolicy;

#[policy]
impl CadernoRunPolicy {
    /// The reconciliation audit is for administrators (`law.publications.audit`).
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.publications.audit")
            .await
            .unwrap_or(false)
    }
}
