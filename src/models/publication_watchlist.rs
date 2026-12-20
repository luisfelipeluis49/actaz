use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};

pub const KIND_CONTACT: &str = "contact";
pub const KIND_CUSTOM_TERM: &str = "custom_term";
pub const WATCHLIST_KINDS: &[&str] = &[KIND_CONTACT, KIND_CUSTOM_TERM];

pub const STATUS_PENDING_REVIEW: &str = "pending_review";
pub const STATUS_LINKED: &str = "linked";
pub const STATUS_DISMISSED: &str = "dismissed";
pub const STATUS_EXPIRED: &str = "expired";
pub const TERMINAL_HIT_STATUSES: &[&str] = &[STATUS_LINKED, STATUS_DISMISSED, STATUS_EXPIRED];

/// DJEN Comunica API requires at least 5 characters for `nomeParte` and `texto`.
pub const MIN_TERM_CHARS: usize = 5;
pub const MAX_TERM_CHARS: usize = 200;
pub const MAX_PURPOSE_CHARS: usize = 500;
/// Unlinked/pending watchlist hits expire after 30 days (LGPD minimisation, #217).
pub const HIT_RETENTION_DAYS: i64 = 30;

/// Firm-scoped DJEN monitoring entry by party name (`contact`) or custom term (`custom_term`) (#217).
#[model]
pub struct PublicationWatchlist {
    pub id: i64,
    pub firm_id: i64,
    pub kind: String,
    pub contact_id: Option<i64>,
    pub term: String,
    pub purpose_note: Option<String>,
    #[default]
    pub active: bool,
    pub created_by_user_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Staged publication hit returned by a watchlist query, awaiting explicit human homonym review (#217).
#[model]
pub struct PublicationWatchlistHit {
    pub id: i64,
    pub firm_id: i64,
    pub watchlist_id: i64,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub source: String,
    pub source_id: String,
    pub tribunal: Option<String>,
    pub case_number: Option<String>,
    pub availability_date: civil::Date,
    pub matched_term: String,
    pub excerpt: String,
    pub source_url: Option<String>,
    #[default]
    pub status: String,
    #[default]
    pub homonym_warning: bool,
    #[default]
    pub homonym_confirmed: bool,
    pub reviewed_by_user_id: Option<i64>,
    pub reviewed_at: Option<Timestamp>,
    pub expires_at: Timestamp,
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl PublicationWatchlistHit {
    pub fn is_terminal(&self) -> bool {
        TERMINAL_HIT_STATUSES.contains(&self.status.as_str())
    }
}

pub struct PublicationWatchlistPolicy;

#[policy]
impl PublicationWatchlistPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.view").await
    }

    pub async fn view(user: &User, watchlist: &PublicationWatchlist) -> bool {
        Self::has(user, watchlist.firm_id, "law.publications.view").await
    }

    pub async fn manage_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.manage").await
    }

    pub async fn manage(user: &User, watchlist: &PublicationWatchlist) -> bool {
        Self::has(user, watchlist.firm_id, "law.publications.manage").await
    }
}

impl PublicationWatchlistPolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}
