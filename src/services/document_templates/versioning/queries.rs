use std::collections::BTreeSet;

use laravel::db::{self, FromRow};

use super::{PinnedClause, PinnedRef};
use crate::models::{DocumentClause, DocumentTemplate};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::grammar::{self, Context};

/// Clause references in a template version, pinned to the clause versions that are current right now.
pub async fn pin_clauses(firm_id: i64, source: &str) -> laravel::Result<Vec<PinnedRef>> {
    let parsed = grammar::parse(source, Context::Template).map_err(|e| field_error("source", &e.0))?;
    let mut pins = Vec::new();
    let mut seen = BTreeSet::new();
    for clause_id in parsed.clause_refs {
        if !seen.insert(clause_id) {
            continue;
        }
        let rows = db::query!(
            "SELECT current_version_id, active FROM document_clauses
             WHERE firm_id = {firm_id} AND id = {clause_id}"
        )
        .select_as::<PinnedClause>()
        .await?;
        let Some(row) = rows.into_iter().next() else {
            return Err(field_error("source", "Uma cláusula referenciada não existe."));
        };
        if !row.active {
            return Err(field_error("source", "Uma cláusula referenciada está inativa."));
        }
        let Some(version) = row.current_version_id else {
            return Err(field_error("source", "Uma cláusula referenciada não tem versão."));
        };
        pins.push(PinnedRef {
            clause_id,
            clause_version_id: version,
        });
    }
    Ok(pins)
}

/// Merge fields used by a template, including every pinned clause body, sorted.
pub async fn required_fields(firm_id: i64, source: &str, pins: &[PinnedRef]) -> laravel::Result<Vec<String>> {
    let parsed = grammar::parse(source, Context::Template).map_err(|e| field_error("source", &e.0))?;
    let mut fields: BTreeSet<String> = parsed.fields;
    for pin in pins {
        let version_id = pin.clause_version_id;
        let rows =
            db::query!("SELECT body FROM document_clause_versions WHERE firm_id = {firm_id} AND id = {version_id}")
                .select_as::<ClauseBodyRow>()
                .await?;
        if let Some(row) = rows.into_iter().next() {
            let clause = grammar::parse(&row.body, Context::Clause).map_err(|e| field_error("source", &e.0))?;
            fields.extend(clause.fields);
        }
    }
    Ok(fields.into_iter().collect())
}

#[derive(FromRow)]
struct ClauseBodyRow {
    body: String,
}

/// The live template for a firm, if any. Used by the handlers and by generation.
pub async fn find_template(firm_id: i64, template_id: i64) -> laravel::Result<DocumentTemplate> {
    DocumentTemplate::query()
        .filter(DocumentTemplate::firm_id.eq(firm_id) & DocumentTemplate::id.eq(template_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The clause, if it belongs to the firm.
pub async fn find_clause(firm_id: i64, clause_id: i64) -> laravel::Result<DocumentClause> {
    DocumentClause::query()
        .filter(DocumentClause::firm_id.eq(firm_id) & DocumentClause::id.eq(clause_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
