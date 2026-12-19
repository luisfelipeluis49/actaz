use laravel::db::{self, Transaction};
use serde_json::json;

use super::{ClauseInput, LockedClause, STALE_MESSAGE, audit};
use crate::models::document_template::CLAUSE_CATEGORIES;
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::grammar::{self, Context};

fn check_clause_input(input: &ClauseInput<'_>) -> laravel::Result<()> {
    if !CLAUSE_CATEGORIES.contains(&input.category) {
        return Err(field_error("category", "Selecione uma categoria de cláusula válida."));
    }
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(field_error("title", "Informe um título com até 200 caracteres."));
    }
    if input.tags.chars().count() > 300 {
        return Err(field_error("tags", "As etiquetas podem ter até 300 caracteres."));
    }
    if input.applies_to.is_some_and(|value| value.chars().count() > 120) {
        return Err(field_error(
            "applies_to",
            "A área de aplicação pode ter até 120 caracteres.",
        ));
    }
    grammar::parse(input.body, Context::Clause).map_err(|e| field_error("body", &e.0))?;
    Ok(())
}

pub(super) fn check_change_note(note: Option<&str>) -> laravel::Result<()> {
    if note.is_some_and(|value| value.chars().count() > 500) {
        return Err(field_error(
            "change_note",
            "A nota de alteração pode ter até 500 caracteres.",
        ));
    }
    Ok(())
}

/// Creates a clause with its first version.
pub async fn create_clause(firm_id: i64, actor_id: i64, input: ClauseInput<'_>) -> laravel::Result<i64> {
    check_clause_input(&input)?;
    check_change_note(input.change_note)?;
    let title = input.title.trim().to_string();
    let clause_id = db::transaction(async |tx| {
        let clause_id = tx
            .query(
                "INSERT INTO document_clauses (firm_id, category, title, tags, applies_to, active, revision, created_by_id)
                 VALUES ($1, $2, $3, $4, $5, TRUE, 1, $6) RETURNING id",
            )
            .bind(firm_id)
            .bind(input.category)
            .bind(&title)
            .bind(input.tags)
            .bind(input.applies_to)
            .bind(actor_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        let version_id = insert_clause_version(tx, firm_id, clause_id, 1, &input, &title, actor_id).await?;
        tx.query("UPDATE document_clauses SET current_version_id = $1 WHERE firm_id = $2 AND id = $3")
            .bind(version_id)
            .bind(firm_id)
            .bind(clause_id)
            .update()
            .await?;
        Ok(clause_id)
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.clausula.criada",
        "document_clause",
        clause_id,
        json!({}),
    )
    .await;
    Ok(clause_id)
}

/// Adds a new immutable version to a clause. Requires the caller's current `revision`.
pub async fn new_clause_version(
    firm_id: i64,
    actor_id: i64,
    clause_id: i64,
    expected_revision: i64,
    input: ClauseInput<'_>,
) -> laravel::Result<i64> {
    check_clause_input(&input)?;
    check_change_note(input.change_note)?;
    let title = input.title.trim().to_string();
    let version_id = db::transaction(async |tx| {
        let locked = lock_clause(tx, firm_id, clause_id).await?;
        if locked.revision != expected_revision {
            return Err(laravel::abort_with(409, STALE_MESSAGE));
        }
        let number = next_clause_version_number(tx, clause_id).await?;
        let version_id = insert_clause_version(tx, firm_id, clause_id, number, &input, &title, actor_id).await?;
        update_clause_header(tx, firm_id, clause_id, &input, &title, version_id).await?;
        Ok(version_id)
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.clausula.versao",
        "document_clause",
        clause_id,
        json!({ "version_id": version_id }),
    )
    .await;
    Ok(version_id)
}

async fn update_clause_header(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    clause_id: i64,
    input: &ClauseInput<'_>,
    title: &str,
    version_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_clauses
         SET category = $1, title = $2, tags = $3, applies_to = $4, current_version_id = $5,
             revision = revision + 1, updated_at = now()
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(input.category)
    .bind(title)
    .bind(input.tags)
    .bind(input.applies_to)
    .bind(version_id)
    .bind(firm_id)
    .bind(clause_id)
    .update()
    .await?;
    Ok(())
}

/// Switches a clause on or off. Inactive clauses cannot be pinned by a new template version or publication.
pub async fn set_clause_active(
    firm_id: i64,
    actor_id: i64,
    clause_id: i64,
    expected_revision: i64,
    active: bool,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let locked = lock_clause(tx, firm_id, clause_id).await?;
        if locked.revision != expected_revision {
            return Err(laravel::abort_with(409, STALE_MESSAGE));
        }
        tx.query(
            "UPDATE document_clauses SET active = $1, revision = revision + 1, updated_at = now()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(active)
        .bind(firm_id)
        .bind(clause_id)
        .update()
        .await?;
        Ok(())
    })
    .await?;
    let action = if active {
        "modelos.clausula.ativada"
    } else {
        "modelos.clausula.desativada"
    };
    audit(firm_id, actor_id, action, "document_clause", clause_id, json!({})).await;
    Ok(())
}

async fn insert_clause_version(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    clause_id: i64,
    number: i32,
    input: &ClauseInput<'_>,
    title: &str,
    actor_id: i64,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO document_clause_versions
            (firm_id, clause_id, version_number, category, title, tags, applies_to, body, change_note, created_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(firm_id)
    .bind(clause_id)
    .bind(number)
    .bind(input.category)
    .bind(title)
    .bind(input.tags)
    .bind(input.applies_to)
    .bind(input.body)
    .bind(input.change_note)
    .bind(actor_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn lock_clause(tx: &mut Transaction<'_>, firm_id: i64, clause_id: i64) -> laravel::Result<LockedClause> {
    tx.query("SELECT revision FROM document_clauses WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(clause_id)
        .select_as::<LockedClause>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))
}

async fn next_clause_version_number(tx: &mut Transaction<'_>, clause_id: i64) -> laravel::Result<i32> {
    tx.query("SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_clause_versions WHERE clause_id = $1")
        .bind(clause_id)
        .scalar::<i32>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
