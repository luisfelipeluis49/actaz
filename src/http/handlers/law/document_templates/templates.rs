use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::PATH;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DocumentTemplatePolicy, User};
use crate::services::document_templates::versioning::{self, TemplateInput};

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

pub(super) async fn store_template(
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

pub(super) async fn store_template_version(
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

pub(super) async fn publish(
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

pub(super) async fn unpublish(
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
