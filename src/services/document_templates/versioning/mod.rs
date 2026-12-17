//! Clause and template versioning (ADR 0066).
//!
//! Every content edit inserts a new immutable version. Each mutation locks the parent row (`FOR UPDATE`), checks the
//! caller's `revision` first, and writes in the same transaction. A stale tab gets 409 and nothing changes.

use laravel::db::FromRow;

mod clauses;
mod queries;
mod templates;

pub use clauses::{create_clause, new_clause_version, set_clause_active};
pub use queries::{find_clause, find_template, pin_clauses, required_fields};
pub use templates::{create_template, new_template_version, publish, unpublish};

pub const STALE_MESSAGE: &str = "Este modelo foi atualizado em outra aba. Recarregue a página antes de continuar.";

/// Content of one clause version. `active` is not versioned: it is a switch on the clause itself.
pub struct ClauseInput<'a> {
    pub category: &'a str,
    pub title: &'a str,
    pub tags: &'a str,
    pub applies_to: Option<&'a str>,
    pub body: &'a str,
    pub change_note: Option<&'a str>,
}

pub struct TemplateInput<'a> {
    pub name: &'a str,
    pub document_type: &'a str,
    pub restricted: bool,
    pub source: &'a str,
    pub change_note: Option<&'a str>,
}

#[derive(FromRow)]
struct LockedClause {
    revision: i64,
}

#[derive(FromRow)]
struct LockedTemplate {
    revision: i64,
    published_version_id: Option<i64>,
}

#[derive(FromRow)]
struct PinnedClause {
    current_version_id: Option<i64>,
    active: bool,
}

/// One pinned clause reference: the clause and the version that rendering will use.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PinnedRef {
    pub clause_id: i64,
    pub clause_version_id: i64,
}

async fn audit(firm_id: i64, actor_id: i64, action: &str, subject: &str, subject_id: i64, metadata: serde_json::Value) {
    // Activity logging is best effort here: the version rows themselves are the immutable record.
    let _ = crate::models::record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some(subject),
        Some(subject_id),
        metadata,
    )
    .await;
}
