//! Clause and template versioning (ADR 0066).
//!
//! Every content edit inserts a new immutable version. Each mutation locks the parent row (`FOR UPDATE`), checks the
//! caller's `revision` first, and writes in the same transaction. A stale tab gets 409 and nothing changes.

use std::collections::BTreeSet;

use laravel::db::{self, AnyTransaction, FromRow};
use serde_json::json;

use crate::models::document_template::{CLAUSE_CATEGORIES, PUBLICATION_PUBLISHED, PUBLICATION_UNPUBLISHED};
use crate::models::{DocumentClause, DocumentTemplate};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::grammar::{self, Context};
use crate::services::vault::DOCUMENT_KINDS;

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

fn check_change_note(note: Option<&str>) -> laravel::Result<()> {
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
        tx.query(
            "UPDATE document_clauses
             SET category = $1, title = $2, tags = $3, applies_to = $4, current_version_id = $5,
                 revision = revision + 1, updated_at = now()
             WHERE firm_id = $6 AND id = $7",
        )
        .bind(input.category)
        .bind(&title)
        .bind(input.tags)
        .bind(input.applies_to)
        .bind(version_id)
        .bind(firm_id)
        .bind(clause_id)
        .update()
        .await?;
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

/// Creates a template with its first (unpublished) version. Clause references are pinned to the current versions.
pub async fn create_template(firm_id: i64, actor_id: i64, input: TemplateInput<'_>) -> laravel::Result<i64> {
    check_template_header(&input)?;
    let pins = pin_clauses(firm_id, input.source).await?;
    let required = required_fields(firm_id, input.source, &pins).await?;
    let name = input.name.trim().to_string();
    let template_id = db::transaction(async |tx| {
        let template_id = tx
            .query(
                "INSERT INTO document_templates (firm_id, name, document_type, restricted, revision, created_by_id)
                 VALUES ($1, $2, $3, $4, 1, $5) RETURNING id",
            )
            .bind(firm_id)
            .bind(&name)
            .bind(input.document_type)
            .bind(input.restricted)
            .bind(actor_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        insert_template_version(
            tx,
            NewTemplateVersion {
                firm_id,
                template_id,
                number: 1,
                input: &input,
                pins: &pins,
                required: &required,
                actor_id,
            },
        )
        .await?;
        Ok(template_id)
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.criado",
        "document_template",
        template_id,
        json!({}),
    )
    .await;
    Ok(template_id)
}

/// Adds a new immutable version to a template and updates its header fields. The new version is unpublished until
/// [`publish`] is called, so the published version keeps generating until then.
pub async fn new_template_version(
    firm_id: i64,
    actor_id: i64,
    template_id: i64,
    expected_revision: i64,
    input: TemplateInput<'_>,
) -> laravel::Result<i64> {
    check_template_header(&input)?;
    let pins = pin_clauses(firm_id, input.source).await?;
    let required = required_fields(firm_id, input.source, &pins).await?;
    let version_id = db::transaction(async |tx| {
        let locked = lock_template(tx, firm_id, template_id).await?;
        if locked.revision != expected_revision {
            return Err(laravel::abort_with(409, STALE_MESSAGE));
        }
        let number = next_template_version_number(tx, template_id).await?;
        let version_id = insert_template_version(
            tx,
            NewTemplateVersion {
                firm_id,
                template_id,
                number,
                input: &input,
                pins: &pins,
                required: &required,
                actor_id,
            },
        )
        .await?;
        tx.query(
            "UPDATE document_templates
             SET name = $1, document_type = $2, restricted = $3, revision = revision + 1, updated_at = now()
             WHERE firm_id = $4 AND id = $5",
        )
        .bind(input.name.trim())
        .bind(input.document_type)
        .bind(input.restricted)
        .bind(firm_id)
        .bind(template_id)
        .update()
        .await?;
        Ok(version_id)
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.versao",
        "document_template",
        template_id,
        json!({ "version_id": version_id }),
    )
    .await;
    Ok(version_id)
}

/// Publishes one version. Only published versions generate documents. Publishing a version that is already live,
/// or that pins an inactive clause, is refused.
pub async fn publish(
    firm_id: i64,
    actor_id: i64,
    template_id: i64,
    expected_revision: i64,
    version_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let locked = lock_template(tx, firm_id, template_id).await?;
        if locked.revision != expected_revision {
            return Err(laravel::abort_with(409, STALE_MESSAGE));
        }
        if locked.published_version_id == Some(version_id) {
            return Err(field_error("version_id", "Esta versão já está publicada."));
        }
        let version = tx
            .query(
                "SELECT clause_refs FROM document_template_versions
                 WHERE firm_id = $1 AND template_id = $2 AND id = $3",
            )
            .bind(firm_id)
            .bind(template_id)
            .bind(version_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let pins: Vec<PinnedRef> = serde_json::from_str(&version).map_err(|_| laravel::abort(500))?;
        for pin in &pins {
            let clause = tx
                .query("SELECT current_version_id, active FROM document_clauses WHERE firm_id = $1 AND id = $2")
                .bind(firm_id)
                .bind(pin.clause_id)
                .select_as::<PinnedClause>()
                .await?;
            let Some(clause) = clause.into_iter().next() else {
                return Err(field_error("source", "Uma cláusula referenciada não existe mais."));
            };
            if !clause.active {
                return Err(field_error("source", "Uma cláusula referenciada está inativa."));
            }
            if clause.current_version_id != Some(pin.clause_version_id) {
                return Err(field_error(
                    "source",
                    "Uma cláusula foi alterada depois deste modelo. Crie uma nova versão do modelo antes de publicar.",
                ));
            }
        }
        tx.query(
            "UPDATE document_templates
             SET published_version_id = $1, revision = revision + 1, updated_at = now()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(version_id)
        .bind(firm_id)
        .bind(template_id)
        .update()
        .await?;
        tx.query(
            "INSERT INTO document_template_publications (firm_id, template_id, version_id, action, actor_user_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(firm_id)
        .bind(template_id)
        .bind(version_id)
        .bind(PUBLICATION_PUBLISHED)
        .bind(actor_id)
        .insert()
        .await?;
        Ok(())
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.publicado",
        "document_template",
        template_id,
        json!({ "version_id": version_id }),
    )
    .await;
    Ok(())
}

/// Unpublishes the live version. History stays in `document_template_publications` and the versions themselves.
pub async fn unpublish(firm_id: i64, actor_id: i64, template_id: i64, expected_revision: i64) -> laravel::Result<()> {
    let previous = db::transaction(async |tx| {
        let locked = lock_template(tx, firm_id, template_id).await?;
        if locked.revision != expected_revision {
            return Err(laravel::abort_with(409, STALE_MESSAGE));
        }
        let Some(previous) = locked.published_version_id else {
            return Err(field_error("template_id", "Este modelo não tem versão publicada."));
        };
        tx.query(
            "UPDATE document_templates
             SET published_version_id = NULL, revision = revision + 1, updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(template_id)
        .update()
        .await?;
        tx.query(
            "INSERT INTO document_template_publications (firm_id, template_id, version_id, action, actor_user_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(firm_id)
        .bind(template_id)
        .bind(previous)
        .bind(PUBLICATION_UNPUBLISHED)
        .bind(actor_id)
        .insert()
        .await?;
        Ok(previous)
    })
    .await?;
    audit(
        firm_id,
        actor_id,
        "modelos.despublicado",
        "document_template",
        template_id,
        json!({ "version_id": previous }),
    )
    .await;
    Ok(())
}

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

fn check_template_header(input: &TemplateInput<'_>) -> laravel::Result<()> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(field_error("name", "Informe um nome com até 200 caracteres."));
    }
    if !DOCUMENT_KINDS.contains(&input.document_type) {
        return Err(field_error("document_type", "Selecione um tipo de documento válido."));
    }
    check_change_note(input.change_note)?;
    grammar::parse(input.source, Context::Template).map_err(|e| field_error("source", &e.0))?;
    Ok(())
}

/// One immutable template version to insert, with its pinned clauses and the merge fields it uses.
struct NewTemplateVersion<'a> {
    firm_id: i64,
    template_id: i64,
    number: i32,
    input: &'a TemplateInput<'a>,
    pins: &'a [PinnedRef],
    required: &'a [String],
    actor_id: i64,
}

async fn insert_template_version(tx: &mut AnyTransaction<'_>, version: NewTemplateVersion<'_>) -> laravel::Result<i64> {
    let NewTemplateVersion {
        firm_id,
        template_id,
        number,
        input,
        pins,
        required,
        actor_id,
    } = version;
    let required_json = serde_json::to_string(required).map_err(|_| laravel::abort(500))?;
    let pins_json = serde_json::to_string(pins).map_err(|_| laravel::abort(500))?;
    tx.query(
        "INSERT INTO document_template_versions
            (firm_id, template_id, version_number, source, required_fields, clause_refs, change_note, created_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(firm_id)
    .bind(template_id)
    .bind(number)
    .bind(input.source)
    .bind(required_json)
    .bind(pins_json)
    .bind(input.change_note)
    .bind(actor_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn insert_clause_version(
    tx: &mut AnyTransaction<'_>,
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

async fn lock_clause(tx: &mut AnyTransaction<'_>, firm_id: i64, clause_id: i64) -> laravel::Result<LockedClause> {
    tx.query("SELECT revision FROM document_clauses WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(clause_id)
        .select_as::<LockedClause>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))
}

async fn lock_template(tx: &mut AnyTransaction<'_>, firm_id: i64, template_id: i64) -> laravel::Result<LockedTemplate> {
    tx.query(
        "SELECT revision, published_version_id FROM document_templates
         WHERE firm_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(template_id)
    .select_as::<LockedTemplate>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

async fn next_clause_version_number(tx: &mut AnyTransaction<'_>, clause_id: i64) -> laravel::Result<i32> {
    tx.query("SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_clause_versions WHERE clause_id = $1")
        .bind(clause_id)
        .scalar::<i32>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn next_template_version_number(tx: &mut AnyTransaction<'_>, template_id: i64) -> laravel::Result<i32> {
    tx.query("SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_template_versions WHERE template_id = $1")
        .bind(template_id)
        .scalar::<i32>()
        .await?
        .ok_or_else(|| laravel::abort(500))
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
