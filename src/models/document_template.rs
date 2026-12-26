use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

/// Create, edit and publish document templates and clauses (ADR 0066).
pub const MANAGE_TEMPLATES_PERMISSION: &str = "modelos.gerir";
/// Generate drafts from published templates (ADR 0066).
pub const USE_TEMPLATES_PERMISSION: &str = "modelos.usar";

pub const CLAUSE_CATEGORIES: [&str; 7] = [
    "honorarios",
    "confidencialidade",
    "foro",
    "rescisao",
    "lgpd",
    "procuracao",
    "outros",
];

pub const PUBLICATION_PUBLISHED: &str = "publicado";
pub const PUBLICATION_UNPUBLISHED: &str = "despublicado";

#[model]
pub struct DocumentClause {
    pub id: i64,
    pub firm_id: i64,
    pub category: String,
    pub title: String,
    pub tags: String,
    pub applies_to: Option<String>,
    pub active: bool,
    pub current_version_id: Option<i64>,
    pub revision: i64,
    pub created_by_id: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct DocumentClauseVersion {
    pub id: i64,
    pub firm_id: i64,
    pub clause_id: i64,
    pub version_number: i32,
    pub title: String,
    pub body: String,
    pub change_note: Option<String>,
    pub created_by_id: i64,
    pub created_at: Timestamp,
}

#[model]
pub struct DocumentTemplate {
    pub id: i64,
    pub firm_id: i64,
    pub name: String,
    pub document_type: String,
    pub restricted: bool,
    pub published_version_id: Option<i64>,
    pub revision: i64,
    pub created_by_id: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct DocumentTemplateVersion {
    pub id: i64,
    pub firm_id: i64,
    pub template_id: i64,
    pub version_number: i32,
    pub source: String,
    pub required_fields: String,
    pub clause_refs: String,
    pub change_note: Option<String>,
    pub created_by_id: i64,
    pub created_at: Timestamp,
}

#[model]
pub struct DocumentGeneration {
    pub id: i64,
    pub firm_id: i64,
    pub request_id: String,
    pub template_id: i64,
    pub template_version_id: i64,
    pub clause_version_ids: String,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub vault_document_id: Option<i64>,
    /// Resolved merge-field values as JSON, encrypted with APP_KEY. Scrubbed on contact erasure.
    #[default]
    #[serde(skip)]
    pub values_encrypted: LenientEncrypted<String>,
    pub created_by_id: i64,
    pub created_at: Timestamp,
    pub scrubbed_at: Option<Timestamp>,
}

pub struct DocumentTemplatePolicy;

#[policy]
impl DocumentTemplatePolicy {
    pub async fn manage(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, MANAGE_TEMPLATES_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn generate(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, USE_TEMPLATES_PERMISSION)
            .await
            .unwrap_or(false)
    }
}
