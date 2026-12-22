use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::PATH;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DocumentTemplatePolicy, User};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::generation::{self, GenerateInput};
use crate::services::document_templates::starter;
use crate::services::pdf::PdfRenderer;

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

pub(super) async fn load_starter(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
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

fn preview_row(f: generation::PreviewField) -> PreviewFieldRow {
    PreviewFieldRow {
        name: f.name,
        label: f.label,
        value: f.value,
        status: f.status,
    }
}

pub(super) async fn generate_form(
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
    let fields: Vec<PreviewFieldRow> = preview.fields.into_iter().map(preview_row).collect();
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

pub(super) async fn generate(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    renderer: Inject<dyn PdfRenderer>,
    Valid(input): Valid<GenerateForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentTemplatePolicy::generate, &ctx.firm.id).await?;
    let manual_values: BTreeMap<String, String> = match input.values_json.as_deref().map(str::trim) {
        None | Some("") => BTreeMap::new(),
        Some(raw) => serde_json::from_str(raw).map_err(|_| field_error("valores", "Formato de valores inválido."))?,
    };
    let document = Box::pin(generation::generate(
        &*renderer,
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
