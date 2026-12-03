use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};
use serde_json::json;

use crate::models::{FirmUser, User};

/// A court communication captured for one firm (`docs/domain/publications.md`, ADR 0013).
#[model]
pub struct Publication {
    pub id: i64,
    pub firm_id: i64,
    /// `djen` or `fake`; later other sources behind the same trait.
    pub source: String,
    /// The source's stable id (DJEN `id`). Unique per firm and source: re-imports are idempotent.
    pub source_id: String,
    pub source_hash: Option<String>,
    pub source_url: Option<String>,
    pub tribunal: String,
    pub court_unit: Option<String>,
    pub court_unit_source_id: Option<String>,
    /// Masked CNJ number (Res. CNJ 65/2008).
    pub case_number: Option<String>,
    pub communication_type: Option<String>,
    pub document_type: Option<String>,
    pub procedural_class: Option<String>,
    pub medium: Option<String>,
    /// Data de disponibilização: the only date the source gives.
    pub availability_date: civil::Date,
    /// Data de publicação, computed by the deadline engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º).
    pub publication_date: Option<civil::Date>,
    pub publication_rule_version: Option<String>,
    /// Tribunal HTML, verbatim. Never logged, never rendered as HTML.
    // TODO(#28): encrypt raw_text and raw_payload at rest when the publication matches a sealed case.
    #[serde(skip)]
    pub raw_text: String,
    #[serde(skip)]
    pub raw_payload: serde_json::Value,
    pub content_sha256: String,
    #[default]
    pub source_active: bool,
    pub cancelled_on: Option<civil::Date>,
    pub cancellation_reason: Option<String>,
    pub legal_case_id: Option<i64>,
    /// One of [`MATCH_REASONS`].
    pub match_reason: Option<String>,
    pub matched_by_user_id: Option<i64>,
    /// Member whose OAB registration matched, suggested as responsible.
    pub suggested_user_id: Option<i64>,
    /// One of [`PUBLICATION_STATUSES`].
    pub status: String,
    pub dismissed_reason: Option<String>,
    /// First time a member opened it; `null` means "nova".
    pub seen_at: Option<Timestamp>,
    pub first_seen_at: Timestamp,
    pub last_seen_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Linked to a firm case (by CNJ number or by hand).
pub const STATUS_MATCHED: &str = "matched";
/// Kept because a member's OAB pair is a recipient, but no firm case has its CNJ number.
pub const STATUS_UNMATCHED: &str = "unmatched";
pub const STATUS_DISMISSED: &str = "dismissed";
/// A deadline was created from it.
pub const STATUS_PROCESSED: &str = "processed";
pub const PUBLICATION_STATUSES: &[&str] = &[STATUS_MATCHED, STATUS_UNMATCHED, STATUS_DISMISSED, STATUS_PROCESSED];
/// Statuses still waiting for triage.
pub const PENDING_STATUSES: &[&str] = &[STATUS_MATCHED, STATUS_UNMATCHED];

pub const MATCH_CNJ_NUMBER: &str = "cnj_number";
pub const MATCH_OAB: &str = "oab";
pub const MATCH_MANUAL: &str = "manual";
pub const MATCH_REASONS: &[&str] = &[MATCH_CNJ_NUMBER, MATCH_OAB, MATCH_MANUAL];

impl Publication {
    pub fn is_cancelled(&self) -> bool {
        !self.source_active || self.cancelled_on.is_some()
    }

    pub fn is_pending(&self) -> bool {
        PENDING_STATUSES.contains(&self.status.as_str())
    }
}

/// The previous payload, kept whenever the source content changes (append-only).
#[model]
pub struct PublicationRevision {
    pub id: i64,
    pub firm_id: i64,
    pub publication_id: i64,
    #[serde(skip)]
    pub raw_payload: serde_json::Value,
    pub content_sha256: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Audit row for one source query of an import run.
#[model]
pub struct PublicationImportRun {
    pub id: i64,
    pub firm_id: i64,
    pub source: String,
    pub query_kind: String,
    /// Redacted query identifier, never the full OAB or CNJ number.
    pub query_key: String,
    pub date_from: civil::Date,
    pub date_to: civil::Date,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub http_status: Option<i32>,
    #[default]
    pub requests: i32,
    #[default]
    pub items_seen: i32,
    #[default]
    pub items_kept: i32,
    #[default]
    pub items_new: i32,
    #[default]
    pub items_changed: i32,
    #[default]
    pub items_cancelled: i32,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A deadline created from a publication (#91 uses it to flag deadlines of cancelled publications).
#[model]
pub struct PublicationDeadline {
    pub id: i64,
    pub firm_id: i64,
    pub publication_id: i64,
    pub deadline_id: i64,
    pub created_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct PublicationPolicy;

#[policy]
impl PublicationPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.view").await
    }

    pub async fn view(user: &User, publication: &Publication) -> bool {
        Self::has(user, publication.firm_id, "law.publications.view").await
    }

    /// Linking, dismissing and creating deadlines from a publication.
    pub async fn manage(user: &User, publication: &Publication) -> bool {
        Self::has(user, publication.firm_id, "law.publications.manage").await
    }

    pub async fn manage_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.manage").await
    }
}

impl PublicationPolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}

#[factory(Publication)]
pub struct PublicationFactory;

impl PublicationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Publication> {
        let now = laravel::now().timestamp();
        create!(Publication {
            firm_id: 1,
            source: "fake",
            source_id: format!("{}", fake.unique().number::<u32>(1..=999_999_999)),
            tribunal: "TJSP",
            availability_date: civil::date(2026, 12, 1),
            raw_text: "<p>Intimação de teste.</p>",
            raw_payload: json!({}),
            content_sha256: "0".repeat(64),
            status: STATUS_UNMATCHED,
            first_seen_at: now,
            last_seen_at: now,
        })
    }

    pub fn dismissed(self) -> Self {
        self.state(|publication, _| {
            publication
                .status(STATUS_DISMISSED)
                .dismissed_reason(Some("Sem relação com o escritório".to_string()))
        })
    }
}
