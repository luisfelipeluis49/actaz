//! The frequent opposing parties of a firm (ADR 0025): the list with its undo, and what a mark asks for. A mark is made
//! from a row of a conflict check, so its routes are beside the check of an opportunity and of a case.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::opportunity::OpportunityPolicy;
use crate::services::crm_conflicts::{self, Offer, Report, STALE_MESSAGE};
use crate::services::crm_funnel::field_error;
use crate::support::br_documents::parse_cnpj;

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/partes-frequentes", index);
    route.delete("/erp/crm/partes-frequentes/{id}", destroy);
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OpportunityPolicy::manage_conflicts, ctx.firm.id).await?;
    let parties = crm_conflicts::frequent_parties(ctx.firm.id).await?;
    Ok(inertia::render(
        "Erp/Crm/FrequentParties",
        props! { firm => ctx.firm, parties => parties },
    )
    .without_ssr()
    .with_header("cache-control", "private, no-store"))
}

async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OpportunityPolicy::manage_conflicts, ctx.firm.id).await?;
    if !crm_conflicts::unmark_frequent(ctx.firm.id, &user, id).await? {
        return Err(laravel::abort(404));
    }
    Ok(Redirect::to("/erp/crm/partes-frequentes"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct MarkInput {
    #[validate(required.message("Escolha a parte."), max_length(255).message("Use até :max caracteres."))]
    name: String,
    #[validate(required.message("Informe o motivo."), max_length(300).message("Use até :max caracteres."))]
    reason: String,
    #[validate(max_length(24).message("Informe um CNPJ válido."))]
    cnpj: Option<String>,
}

/// Marks the chosen name, when the check that was just run offers it. `Some`: why it was not marked, as the answer.
pub async fn mark(
    firm_id: i64,
    actor: &User,
    report: &Report,
    input: &MarkInput,
) -> laravel::Result<Option<&'static str>> {
    if let Some(message) = report.message {
        return Ok(Some(message));
    }
    let Some(offer) = report.offer(&input.name) else {
        return Ok(Some(STALE_MESSAGE));
    };
    save(firm_id, actor, offer, input).await?;
    Ok(None)
}

async fn save(firm_id: i64, actor: &User, offer: &Offer, input: &MarkInput) -> laravel::Result<()> {
    let reason = input.reason.trim();
    if reason.is_empty() {
        return Err(field_error("reason", "Informe o motivo."));
    }
    let typed = input.cnpj.as_deref().filter(|value| !value.trim().is_empty());
    let cnpj = typed
        .map(|value| {
            let message = "Informe um CNPJ válido. CPF não é aceito.";
            parse_cnpj(value).ok_or_else(|| field_error("cnpj", message))
        })
        .transpose()?;
    crm_conflicts::mark_frequent(firm_id, actor, offer, reason, cnpj.as_deref()).await
}
