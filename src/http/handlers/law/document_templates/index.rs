use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

use super::STARTER_PREFIX;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    CLAUSE_CATEGORIES, DocumentClause, DocumentClauseVersion, DocumentTemplate, DocumentTemplatePolicy,
    DocumentTemplateVersion, User,
};
use crate::services::document_templates::fields::FIELDS;
use crate::services::vault::DOCUMENT_KINDS;

#[derive(Serialize)]
struct ClauseRow {
    id: i64,
    category: String,
    title: String,
    tags: String,
    applies_to: Option<String>,
    active: bool,
    revision: i64,
    body: Option<String>,
    version_number: Option<i32>,
    starter: bool,
}

#[derive(Serialize)]
struct TemplateVersionRow {
    id: i64,
    version_number: i32,
    published: bool,
    change_note: Option<String>,
}

#[derive(Serialize)]
struct TemplateRow {
    id: i64,
    name: String,
    document_type: String,
    restricted: bool,
    revision: i64,
    published_version_id: Option<i64>,
    source: Option<String>,
    versions: Vec<TemplateVersionRow>,
    starter: bool,
}

#[derive(Serialize)]
struct FieldRow {
    name: &'static str,
    label: &'static str,
    source: &'static str,
}

pub(super) async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let can_manage = DocumentTemplatePolicy::manage(&user, &ctx.firm.id).await;
    let can_generate = DocumentTemplatePolicy::generate(&user, &ctx.firm.id).await;
    if !can_manage && !can_generate {
        return Err(laravel::abort(403));
    }

    let firm_id = ctx.firm.id;
    let clauses = if can_manage {
        clause_rows(firm_id).await?
    } else {
        Vec::new()
    };
    let templates = template_rows(firm_id, can_manage).await?;
    let fields: Vec<FieldRow> = FIELDS
        .iter()
        .map(|(name, label, source)| FieldRow { name, label, source })
        .collect();

    Ok(inertia::render(
        "Erp/Law/DocumentTemplates",
        props! {
            firm => ctx.firm,
            clauses => clauses,
            templates => templates,
            categories => CLAUSE_CATEGORIES,
            document_types => DOCUMENT_KINDS,
            fields => fields,
            can_manage => can_manage,
            can_generate => can_generate,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn clause_rows(firm_id: i64) -> laravel::Result<Vec<ClauseRow>> {
    let rows = DocumentClause::query()
        .filter(DocumentClause::firm_id.eq(firm_id))
        .order_by(DocumentClause::id.desc())
        .limit(200)
        .get()
        .await?;
    let mut clauses = Vec::with_capacity(rows.len());
    for clause in rows {
        let body = match clause.current_version_id {
            Some(version_id) => {
                DocumentClauseVersion::query()
                    .filter(DocumentClauseVersion::firm_id.eq(firm_id) & DocumentClauseVersion::id.eq(version_id))
                    .first()
                    .await?
            }
            None => None,
        };
        clauses.push(ClauseRow {
            starter: clause.title.starts_with(STARTER_PREFIX),
            id: clause.id,
            category: clause.category,
            title: clause.title,
            tags: clause.tags,
            applies_to: clause.applies_to,
            active: clause.active,
            revision: clause.revision,
            version_number: body.as_ref().map(|v| v.version_number),
            body: body.map(|v| v.body),
        });
    }
    Ok(clauses)
}

async fn template_rows(firm_id: i64, can_manage: bool) -> laravel::Result<Vec<TemplateRow>> {
    let templates_rows = DocumentTemplate::query()
        .filter(DocumentTemplate::firm_id.eq(firm_id))
        .order_by(DocumentTemplate::id.desc())
        .limit(100)
        .get()
        .await?;
    let mut templates = Vec::with_capacity(templates_rows.len());
    for template in templates_rows {
        // Generation is limited to published templates the user may use. Drafts stay in the management view.
        if !can_manage && (template.published_version_id.is_none() || template.restricted) {
            continue;
        }
        let versions = if can_manage {
            template_versions(firm_id, &template).await?
        } else {
            Vec::new()
        };
        let source = match (can_manage, template.published_version_id) {
            (true, Some(version_id)) => published_source(firm_id, version_id).await?,
            _ => None,
        };
        templates.push(TemplateRow {
            starter: template.name.starts_with(STARTER_PREFIX),
            id: template.id,
            name: template.name,
            document_type: template.document_type,
            restricted: template.restricted,
            revision: template.revision,
            published_version_id: template.published_version_id,
            source,
            versions,
        });
    }
    Ok(templates)
}

async fn template_versions(firm_id: i64, template: &DocumentTemplate) -> laravel::Result<Vec<TemplateVersionRow>> {
    let versions = DocumentTemplateVersion::query()
        .filter(DocumentTemplateVersion::firm_id.eq(firm_id) & DocumentTemplateVersion::template_id.eq(template.id))
        .order_by(DocumentTemplateVersion::version_number.desc())
        .limit(20)
        .get()
        .await?;
    Ok(versions
        .into_iter()
        .map(|v| TemplateVersionRow {
            published: template.published_version_id == Some(v.id),
            id: v.id,
            version_number: v.version_number,
            change_note: v.change_note,
        })
        .collect())
}

async fn published_source(firm_id: i64, version_id: i64) -> laravel::Result<Option<String>> {
    let version = DocumentTemplateVersion::query()
        .filter(DocumentTemplateVersion::firm_id.eq(firm_id) & DocumentTemplateVersion::id.eq(version_id))
        .first()
        .await?;
    Ok(version.map(|v| v.source))
}
