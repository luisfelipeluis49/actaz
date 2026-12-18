use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::PATH;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DocumentTemplatePolicy, User};
use crate::services::document_templates::versioning::{self, ClauseInput};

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

pub(super) async fn store_clause(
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

pub(super) async fn store_clause_version(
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

pub(super) async fn set_clause_active(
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
