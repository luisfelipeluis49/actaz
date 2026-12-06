use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    CLAUSE_CATEGORIES, DocumentClause, DocumentClauseVersion, DocumentTemplate, DocumentTemplatePolicy,
    DocumentTemplateVersion, User,
};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::fields::FIELDS;
use crate::services::document_templates::generation::{self, GenerateInput};
use crate::services::document_templates::starter;
use crate::services::document_templates::versioning::{self, ClauseInput, TemplateInput};
use crate::services::vault::DOCUMENT_KINDS;

const PATH: &str = "/erp/juridico/modelos";
const STARTER_PREFIX: &str = "Modelo inicial: ";

pub fn routes(route: &mut Router) {
    route.get("/erp/juridico/modelos", index);
    route.post("/erp/juridico/modelos", store_template);
    route.post("/erp/juridico/modelos/clausulas", store_clause);
    route.post("/erp/juridico/modelos/clausulas/{id}/versoes", store_clause_version);
    route.post("/erp/juridico/modelos/clausulas/{id}/ativo", set_clause_active);
    route.post("/erp/juridico/modelos/carregar-iniciais", load_starter);
    route.post("/erp/juridico/modelos/{id}/versoes", store_template_version);
    route.post("/erp/juridico/modelos/{id}/publicar", publish);
    route.post("/erp/juridico/modelos/{id}/despublicar", unpublish);
    route.get("/erp/juridico/modelos/{id}/gerar", generate_form);
    route.post("/erp/juridico/modelos/{id}/gerar", generate);
}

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

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let can_manage = DocumentTemplatePolicy::manage(&user, &ctx.firm.id).await;
    let can_generate = DocumentTemplatePolicy::generate(&user, &ctx.firm.id).await;
    if !can_manage && !can_generate {
        return Err(laravel::abort(403));
    }

    let mut clauses = Vec::new();
    if can_manage {
        let rows = DocumentClause::query()
            .filter(DocumentClause::firm_id.eq(ctx.firm.id))
            .order_by(DocumentClause::id.desc())
            .limit(200)
            .get()
            .await?;
        for clause in rows {
            let body = match clause.current_version_id {
                Some(version_id) => {
                    DocumentClauseVersion::query()
                        .filter(
                            DocumentClauseVersion::firm_id.eq(ctx.firm.id) & DocumentClauseVersion::id.eq(version_id),
                        )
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
    }

    let templates_rows = DocumentTemplate::query()
        .filter(DocumentTemplate::firm_id.eq(ctx.firm.id))
        .order_by(DocumentTemplate::id.desc())
        .limit(100)
        .get()
        .await?;
    let mut templates = Vec::with_capacity(templates_rows.len());
    for template in templates_rows {
        let versions = if can_manage {
            DocumentTemplateVersion::query()
                .filter(
                    DocumentTemplateVersion::firm_id.eq(ctx.firm.id)
                        & DocumentTemplateVersion::template_id.eq(template.id),
                )
                .order_by(DocumentTemplateVersion::version_number.desc())
                .limit(20)
                .get()
                .await?
                .into_iter()
                .map(|v| TemplateVersionRow {
                    published: template.published_version_id == Some(v.id),
                    id: v.id,
                    version_number: v.version_number,
                    change_note: v.change_note,
                })
                .collect()
        } else {
            Vec::new()
        };
        let source = match (can_manage, template.published_version_id) {
            (true, Some(version_id)) => DocumentTemplateVersion::query()
                .filter(DocumentTemplateVersion::firm_id.eq(ctx.firm.id) & DocumentTemplateVersion::id.eq(version_id))
                .first()
                .await?
                .map(|v| v.source),
            _ => None,
        };
        // Generation is limited to published templates the user may use. Drafts stay in the management view.
        if !can_manage && template.published_version_id.is_none() {
            continue;
        }
        if !can_manage && template.restricted {
            continue;
        }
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

#[laravel::input]
#[validate(authenticated)]
pub struct ClauseForm {
    #[validate(required, max_length(40))]
    pub category: String,
    #[validate(required, max_length(200))]
    pub title: String,
    #[validate(required, max_length(20000))]
    pub body: String,
    #[validate(max_length(300))]
    pub tags: Option<String>,
    #[validate(max_length(120))]
    pub applies_to: Option<String>,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ClauseVersionForm {
    pub expected_revision: i64,
    #[validate(required, max_length(40))]
    pub category: String,
    #[validate(required, max_length(200))]
    pub title: String,
    #[validate(required, max_length(20000))]
    pub body: String,
    #[validate(max_length(300))]
    pub tags: Option<String>,
    #[validate(max_length(120))]
    pub applies_to: Option<String>,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ClauseActiveForm {
    pub expected_revision: i64,
    pub active: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TemplateForm {
    #[validate(required, max_length(200))]
    pub name: String,
    #[validate(required, max_length(40))]
    pub document_type: String,
    pub restricted: Option<bool>,
    #[validate(required, max_length(65536))]
    pub source: String,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TemplateVersionForm {
    pub expected_revision: i64,
    #[validate(required, max_length(200))]
    pub name: String,
    #[validate(required, max_length(40))]
    pub document_type: String,
    pub restricted: Option<bool>,
    #[validate(required, max_length(65536))]
    pub source: String,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PublishForm {
    pub expected_revision: i64,
    pub version_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionForm {
    pub expected_revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct GenerateForm {
    #[validate(required, max_length(64))]
    pub request_id: String,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    #[validate(max_length(40000))]
    pub values_json: Option<String>,
}

fn clause_input<'a>(
    category: &'a str,
    title: &'a str,
    tags: Option<&'a str>,
    applies_to: Option<&'a str>,
    body: &'a str,
    change_note: Option<&'a str>,
) -> ClauseInput<'a> {
    ClauseInput {
        category,
        title,
        tags: tags.map(str::trim).unwrap_or(""),
        applies_to: applies_to.map(str::trim).filter(|v| !v.is_empty()),
        body,
        change_note: change_note.map(str::trim).filter(|v| !v.is_empty()),
    }
}

async fn store_clause(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ClauseForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::create_clause(
        ctx.firm.id,
        user.id,
        clause_input(
            &input.category,
            &input.title,
            input.tags.as_deref(),
            input.applies_to.as_deref(),
            &input.body,
            input.change_note.as_deref(),
        ),
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "Cláusula criada."))
}

async fn store_clause_version(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ClauseVersionForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::find_clause(ctx.firm.id, id).await?;
    versioning::new_clause_version(
        ctx.firm.id,
        user.id,
        id,
        input.expected_revision,
        clause_input(
            &input.category,
            &input.title,
            input.tags.as_deref(),
            input.applies_to.as_deref(),
            &input.body,
            input.change_note.as_deref(),
        ),
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "Nova versão da cláusula salva."))
}

async fn set_clause_active(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ClauseActiveForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::find_clause(ctx.firm.id, id).await?;
    versioning::set_clause_active(ctx.firm.id, user.id, id, input.expected_revision, input.active).await?;
    Ok(Redirect::to(PATH).with("status", "Cláusula atualizada."))
}

async fn store_template(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<TemplateForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::create_template(
        ctx.firm.id,
        user.id,
        TemplateInput {
            name: &input.name,
            document_type: &input.document_type,
            restricted: input.restricted.unwrap_or(false),
            source: &input.source,
            change_note: input.change_note.as_deref().map(str::trim).filter(|v| !v.is_empty()),
        },
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "Modelo criado. Publique uma versão para gerar documentos."))
}

async fn store_template_version(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<TemplateVersionForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::find_template(ctx.firm.id, id).await?;
    versioning::new_template_version(
        ctx.firm.id,
        user.id,
        id,
        input.expected_revision,
        TemplateInput {
            name: &input.name,
            document_type: &input.document_type,
            restricted: input.restricted.unwrap_or(false),
            source: &input.source,
            change_note: input.change_note.as_deref().map(str::trim).filter(|v| !v.is_empty()),
        },
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "Nova versão do modelo salva (não publicada)."))
}

async fn publish(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<PublishForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::find_template(ctx.firm.id, id).await?;
    versioning::publish(ctx.firm.id, user.id, id, input.expected_revision, input.version_id).await?;
    Ok(Redirect::to(PATH).with("status", "Versão publicada."))
}

async fn unpublish(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevisionForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    versioning::find_template(ctx.firm.id, id).await?;
    versioning::unpublish(ctx.firm.id, user.id, id, input.expected_revision).await?;
    Ok(Redirect::to(PATH).with("status", "Modelo despublicado. O histórico foi mantido."))
}

async fn load_starter(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::manage, &ctx.firm.id).await?;
    let report = starter::load(ctx.firm.id, user.id).await?;
    let message = format!(
        "Modelos iniciais carregados: {} cláusulas e {} modelos. Revise antes do uso.",
        report.clauses_created, report.templates_created
    );
    Ok(Redirect::to(PATH).with("status", message))
}

#[derive(Serialize)]
struct PreviewFieldRow {
    name: String,
    label: String,
    value: Option<String>,
    status: &'static str,
}

#[laravel::query]
pub struct GenerateQuery {
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
}

async fn generate_form(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Query(query): Query<GenerateQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::generate, &ctx.firm.id).await?;
    let preview = Box::pin(generation::preview(
        &user,
        ctx.firm.id,
        id,
        query.legal_case_id,
        query.contact_id,
    ))
    .await?;
    let request_id = uuid::Uuid::new_v4().to_string();
    let fields: Vec<PreviewFieldRow> = preview
        .fields
        .into_iter()
        .map(|f| PreviewFieldRow {
            name: f.name,
            label: f.label,
            value: f.value,
            status: f.status,
        })
        .collect();
    Ok(inertia::render(
        "Erp/Law/DocumentTemplateGenerate",
        props! {
            firm => ctx.firm,
            template_id => id,
            template_name => preview.template.name,
            document_type => preview.template.document_type,
            version_number => preview.version.version_number,
            fields => fields,
            missing => preview.missing,
            case_visible => preview.case_visible,
            legal_case_id => query.legal_case_id,
            contact_id => query.contact_id,
            request_id => request_id,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn generate(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<GenerateForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::generate, &ctx.firm.id).await?;
    let manual_values: BTreeMap<String, String> = match input.values_json.as_deref().map(str::trim) {
        None | Some("") => BTreeMap::new(),
        Some(raw) => serde_json::from_str(raw).map_err(|_| field_error("valores", "Formato de valores inválido."))?,
    };
    let document = Box::pin(generation::generate(
        &user,
        ctx.firm.id,
        id,
        GenerateInput {
            request_id: &input.request_id,
            legal_case_id: input.legal_case_id,
            contact_id: input.contact_id,
            manual_values,
        },
    ))
    .await?;
    Ok(Redirect::to("/erp/juridico/documentos").with(
        "status",
        format!("Minuta criada no Cofre como rascunho (documento #{}).", document.id),
    ))
}
