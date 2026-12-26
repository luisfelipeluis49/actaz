use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::opportunity::PRACTICE_AREAS;
use crate::models::proposal_template::{ProposalTemplate, ProposalTemplatePolicy};
use crate::models::seccional_fee_minimum::{SeccionalFeeMinimum, SeccionalFeeMinimumPolicy};
use crate::services::crm_funnel::field_error;
use crate::services::crm_proposals::{self as proposals, ProposalTerms};
use crate::support::fees::MAX_CENTS;
use crate::support::lenient_encrypted::report_unreadable;
use crate::support::oab::{OAB_SECTIONS, is_oab_section};

const TEMPLATES: &str = "/erp/crm/propostas/modelos";
const MINIMUMS: &str = "/erp/crm/propostas/tabela-seccional";

pub fn routes(route: &mut Router) {
    route.get(TEMPLATES, templates);
    route.post(TEMPLATES, create_template);
    route.patch("/erp/crm/propostas/modelos/{id}", update_template);
    route.delete("/erp/crm/propostas/modelos/{id}", delete_template);
    route.get(MINIMUMS, minimums);
    route.post(MINIMUMS, create_minimum);
    route.patch("/erp/crm/propostas/tabela-seccional/{id}", update_minimum);
    route.delete("/erp/crm/propostas/tabela-seccional/{id}", delete_minimum);
    route.patch("/erp/crm/propostas/uf-padrao", update_default_uf);
}

pub(super) async fn find_template(firm_id: i64, id: i64) -> laravel::Result<ProposalTemplate> {
    ProposalTemplate::query()
        .filter(ProposalTemplate::firm_id.eq(firm_id) & ProposalTemplate::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn templates(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(ProposalTemplatePolicy::manage, firm_id).await?;
    let rows = ProposalTemplate::query()
        .filter(ProposalTemplate::firm_id.eq(firm_id))
        .order_by(ProposalTemplate::name.asc())
        .get()
        .await?;
    let mut templates = Vec::with_capacity(rows.len());
    for row in rows {
        // Terms that no key opens must not take the other templates away: the editor starts from the usual ones.
        let terms = laravel::crypt::decrypt::<ProposalTerms>(&row.defaults).ok();
        if terms.is_none() {
            report_unreadable("proposal_templates", row.id);
        }
        templates.push(json!({
            "id": row.id, "name": row.name, "practice_area": row.practice_area,
            "terms_unreadable": terms.is_none(), "terms": terms.unwrap_or_default(),
        }));
    }
    Ok(inertia::render(
        "Erp/Crm/Proposals/Templates",
        props! {
            firm => ctx.firm, templates => templates, default_terms => ProposalTerms::default(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct TemplateInput {
    #[validate(required.message("Informe o nome do modelo."), max_length(100).message("Use até :max caracteres."))]
    name: String,
    practice_area: Option<String>,
    terms: ProposalTerms,
}

async fn create_template(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    save_template(user, None, request).await
}

async fn update_template(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    save_template(user, Some(id), request).await
}

async fn save_template(user: User, id: Option<i64>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    if let Some(id) = id {
        find_template(firm_id, id).await?;
    }
    user.authorize(ProposalTemplatePolicy::manage, firm_id).await?;
    let mut input: TemplateInput = request.validate().await?;
    input.terms.validate_size()?;
    validate_area(input.practice_area.as_deref())?;
    if input.terms.fee.mode.is_none() {
        return Err(field_error("terms", "Selecione a modalidade de honorários do modelo."));
    }
    proposals::valid_until(proposals::today()?, input.terms.validity_days.unwrap_or_default())?;
    // Service selection is specific to an opportunity. Terms and pricing defaults are copied.
    input.terms.minimum_id = None;
    input.terms.service_uf = None;
    let defaults = laravel::crypt::encrypt(&input.terms)?;
    let name = input.name.trim();
    if let Some(id) = id {
        query!(
            "UPDATE proposal_templates SET name = {name}, practice_area = {input.practice_area}, defaults = {defaults}
            WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
    } else {
        query!(
            "INSERT INTO proposal_templates (firm_id, name, practice_area, defaults)
            VALUES ({firm_id}, {name}, {input.practice_area}, {defaults})"
        )
        .insert()
        .await?;
    }
    Ok(Redirect::to(TEMPLATES))
}

async fn delete_template(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    find_template(firm_id, id).await?;
    user.authorize(ProposalTemplatePolicy::manage, firm_id).await?;
    query!("DELETE FROM proposal_templates WHERE firm_id = {firm_id} AND id = {id}")
        .delete()
        .await?;
    Ok(Redirect::to(TEMPLATES))
}

async fn minimums(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(SeccionalFeeMinimumPolicy::manage, firm_id).await?;
    let rows = SeccionalFeeMinimum::query()
        .filter(SeccionalFeeMinimum::firm_id.eq(firm_id))
        .order_by(SeccionalFeeMinimum::uf.asc())
        .order_by(SeccionalFeeMinimum::service.asc())
        .get()
        .await?;
    Ok(inertia::render("Erp/Crm/Proposals/Minimums", props! {
        firm => ctx.firm, minimums => rows, states => OAB_SECTIONS, default_uf => proposals::default_uf(firm_id).await?,
    }).without_ssr().encrypt_history(true).with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct MinimumInput {
    uf: String,
    #[validate(required.message("Informe o serviço."), max_length(120).message("Use até :max caracteres."))]
    service: String,
    practice_area: Option<String>,
    minimum_cents: i64,
}

async fn create_minimum(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    save_minimum(user, None, request).await
}

async fn update_minimum(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    save_minimum(user, Some(id), request).await
}

async fn save_minimum(user: User, id: Option<i64>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    if let Some(id) = id {
        proposals::find_minimum(firm_id, id).await?;
    }
    user.authorize(SeccionalFeeMinimumPolicy::manage, firm_id).await?;
    let input: MinimumInput = request.validate().await?;
    validate_area(input.practice_area.as_deref())?;
    validate_uf(&input.uf)?;
    if !(1..=MAX_CENTS).contains(&input.minimum_cents) {
        return Err(field_error(
            "minimum_cents",
            "Informe um mínimo positivo em reais até R$ 10.000.000.000,00.",
        ));
    }
    let service = input.service.trim();
    if let Some(id) = id {
        query!(
            "UPDATE seccional_fee_minimums SET uf = {input.uf}, service = {service},
            practice_area = {input.practice_area}, minimum_cents = {input.minimum_cents}
            WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
    } else {
        query!(
            "INSERT INTO seccional_fee_minimums (firm_id, uf, service, practice_area, minimum_cents)
            VALUES ({firm_id}, {input.uf}, {service}, {input.practice_area}, {input.minimum_cents})"
        )
        .insert()
        .await?;
    }
    Ok(Redirect::to(MINIMUMS))
}

async fn delete_minimum(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    proposals::find_minimum(firm_id, id).await?;
    user.authorize(SeccionalFeeMinimumPolicy::manage, firm_id).await?;
    query!("DELETE FROM seccional_fee_minimums WHERE firm_id = {firm_id} AND id = {id}")
        .delete()
        .await?;
    Ok(Redirect::to(MINIMUMS))
}

#[laravel::input]
#[validate(authenticated)]
struct DefaultUfInput {
    uf: String,
}

async fn update_default_uf(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(SeccionalFeeMinimumPolicy::manage, firm_id).await?;
    let input: DefaultUfInput = request.validate().await?;
    validate_uf(&input.uf)?;
    query!("UPDATE firms SET proposal_default_uf = {input.uf} WHERE id = {firm_id}")
        .update()
        .await?;
    Ok(Redirect::to(MINIMUMS))
}

fn validate_area(area: Option<&str>) -> laravel::Result<()> {
    if area.is_some_and(|area| !PRACTICE_AREAS.contains(&area)) {
        return Err(field_error("practice_area", "Selecione uma área de atuação válida."));
    }
    Ok(())
}

fn validate_uf(uf: &str) -> laravel::Result<()> {
    if !is_oab_section(uf) {
        return Err(field_error("uf", "Selecione uma UF válida."));
    }
    Ok(())
}
