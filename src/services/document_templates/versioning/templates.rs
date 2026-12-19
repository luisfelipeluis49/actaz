use laravel::db::{self, Transaction};
use serde_json::json;

use super::clauses::check_change_note;
use super::queries::{pin_clauses, required_fields};
use super::{LockedTemplate, PinnedClause, PinnedRef, STALE_MESSAGE, TemplateInput, audit};
use crate::models::document_template::{PUBLICATION_PUBLISHED, PUBLICATION_UNPUBLISHED};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::grammar::{self, Context};
use crate::services::vault::DOCUMENT_KINDS;

/// Creates a template with its first (unpublished) version. Clause references are pinned to the current versions.
pub async fn create_template(firm_id: i64, actor_id: i64, input: TemplateInput<'_>) -> laravel::Result<i64> {
    check_template_header(&input)?;
    let pins = pin_clauses(firm_id, input.source).await?;
    let required = required_fields(firm_id, input.source, &pins).await?;
    let template_id = db::transaction(async |tx| {
        let template_id = insert_template_row(tx, firm_id, actor_id, &input).await?;
        let version = NewTemplateVersion {
            firm_id,
            template_id,
            number: 1,
            input: &input,
            pins: &pins,
            required: &required,
            actor_id,
        };
        insert_template_version(tx, version).await?;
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

async fn insert_template_row(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    input: &TemplateInput<'_>,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO document_templates (firm_id, name, document_type, restricted, revision, created_by_id)
         VALUES ($1, $2, $3, $4, 1, $5) RETURNING id",
    )
    .bind(firm_id)
    .bind(input.name.trim().to_string())
    .bind(input.document_type)
    .bind(input.restricted)
    .bind(actor_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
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
        lock_current(tx, firm_id, template_id, expected_revision).await?;
        let number = next_template_version_number(tx, template_id).await?;
        let version = NewTemplateVersion {
            firm_id,
            template_id,
            number,
            input: &input,
            pins: &pins,
            required: &required,
            actor_id,
        };
        let version_id = insert_template_version(tx, version).await?;
        update_template_header(tx, firm_id, template_id, &input).await?;
        Ok(version_id)
    })
    .await?;
    let metadata = json!({ "version_id": version_id });
    audit(
        firm_id,
        actor_id,
        "modelos.versao",
        "document_template",
        template_id,
        metadata,
    )
    .await;
    Ok(version_id)
}

async fn update_template_header(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    template_id: i64,
    input: &TemplateInput<'_>,
) -> laravel::Result<()> {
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
    Ok(())
}

/// Locks the template and rejects a stale `revision` with 409.
async fn lock_current(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    template_id: i64,
    expected_revision: i64,
) -> laravel::Result<LockedTemplate> {
    let locked = lock_template(tx, firm_id, template_id).await?;
    if locked.revision != expected_revision {
        return Err(laravel::abort_with(409, STALE_MESSAGE));
    }
    Ok(locked)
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
        let locked = lock_current(tx, firm_id, template_id, expected_revision).await?;
        if locked.published_version_id == Some(version_id) {
            return Err(field_error("version_id", "Esta versão já está publicada."));
        }
        ensure_pinned_clauses_current(tx, firm_id, template_id, version_id).await?;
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
        record_publication(tx, firm_id, template_id, version_id, PUBLICATION_PUBLISHED, actor_id).await
    })
    .await?;
    let metadata = json!({ "version_id": version_id });
    audit(
        firm_id,
        actor_id,
        "modelos.publicado",
        "document_template",
        template_id,
        metadata,
    )
    .await;
    Ok(())
}

/// Every clause pinned by the version must still exist, be active, and still be at the pinned version.
async fn ensure_pinned_clauses_current(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    template_id: i64,
    version_id: i64,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn record_publication(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    template_id: i64,
    version_id: i64,
    action: &str,
    actor_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO document_template_publications (firm_id, template_id, version_id, action, actor_user_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(firm_id)
    .bind(template_id)
    .bind(version_id)
    .bind(action)
    .bind(actor_id)
    .insert()
    .await?;
    Ok(())
}

/// Unpublishes the live version. History stays in `document_template_publications` and the versions themselves.
pub async fn unpublish(firm_id: i64, actor_id: i64, template_id: i64, expected_revision: i64) -> laravel::Result<()> {
    let previous = db::transaction(async |tx| {
        let locked = lock_current(tx, firm_id, template_id, expected_revision).await?;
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
        record_publication(tx, firm_id, template_id, previous, PUBLICATION_UNPUBLISHED, actor_id).await?;
        Ok(previous)
    })
    .await?;
    let metadata = json!({ "version_id": previous });
    audit(
        firm_id,
        actor_id,
        "modelos.despublicado",
        "document_template",
        template_id,
        metadata,
    )
    .await;
    Ok(())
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

async fn insert_template_version(tx: &mut Transaction<'_>, version: NewTemplateVersion<'_>) -> laravel::Result<i64> {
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

async fn lock_template(tx: &mut Transaction<'_>, firm_id: i64, template_id: i64) -> laravel::Result<LockedTemplate> {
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

async fn next_template_version_number(tx: &mut Transaction<'_>, template_id: i64) -> laravel::Result<i32> {
    tx.query("SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_template_versions WHERE template_id = $1")
        .bind(template_id)
        .scalar::<i32>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
