use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::opportunity::Opportunity;
use crate::models::proposal::{Proposal, ProposalPolicy};
use crate::models::proposal_template::ProposalTemplatePolicy;
use crate::models::seccional_fee_minimum::SeccionalFeeMinimum;
use crate::services::crm_funnel::{field_error, find_opportunity};
use crate::services::crm_proposals::{self as proposals, ProposalTerms};
use crate::support::fees::Assessment;
use crate::support::oab::OAB_SECTIONS;

const BASE: &str = "/erp/crm/oportunidades/{opportunity}/propostas";
const VERSION: &str = "/erp/crm/oportunidades/{opportunity}/propostas/{version}";

pub fn routes(route: &mut Router) {
    route.get(BASE, index);
    route.post(BASE, store);
    route.post("/erp/crm/oportunidades/{opportunity}/propostas/calculo", calculate);
    route.get(VERSION, show);
    route.patch(VERSION, update);
    route.post("/erp/crm/oportunidades/{opportunity}/propostas/{version}/enviar", send);
    route.post(
        "/erp/crm/oportunidades/{opportunity}/propostas/{version}/revisar",
        revise,
    );
    route.post(
        "/erp/crm/oportunidades/{opportunity}/propostas/{version}/aceitar",
        accept,
    );
    route.post(
        "/erp/crm/oportunidades/{opportunity}/propostas/{version}/recusar",
        reject,
    );
    route.get(
        "/erp/crm/oportunidades/{opportunity}/propostas/{version}/imprimir",
        print,
    );
    super::proposal_settings::routes(route);
}

fn path(opportunity_id: i64) -> String {
    format!("/erp/crm/oportunidades/{opportunity_id}/propostas")
}

fn version_path(opportunity_id: i64, id: i64) -> String {
    format!("{}/{id}", path(opportunity_id))
}

async fn context(user: &User, id: i64) -> laravel::Result<(FirmContext, Opportunity)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let opportunity = find_opportunity(ctx.firm.id, id).await?;
    Ok((ctx, opportunity))
}

#[derive(db::FromRow, Serialize)]
struct Summary {
    id: i64,
    series_id: Option<i64>,
    version: i32,
    status: String,
    valid_until: Option<Date>,
}

#[derive(db::FromRow, Serialize)]
struct TemplateChoice {
    id: i64,
    name: String,
}

/// Templates a manager can pick from for this practice area; everyone else gets none.
async fn template_choices(
    firm_id: i64,
    opportunity: &Opportunity,
    can_manage: bool,
) -> laravel::Result<Vec<TemplateChoice>> {
    if !can_manage {
        return Ok(Vec::new());
    }
    query!(
        "SELECT id, name FROM proposal_templates WHERE firm_id = {firm_id}
         AND (practice_area IS NULL OR practice_area = {opportunity.practice_area}) ORDER BY name, id"
    )
    .select_as::<TemplateChoice>()
    .await
}

async fn index(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let (ctx, opportunity) = context(&user, id).await?;
    let firm_id = ctx.firm.id;
    user.authorize(ProposalPolicy::view_any, firm_id).await?;
    let can_manage = ProposalPolicy::manage(&user, firm_id).await;
    proposals::expire(firm_id, id, proposals::today()?).await?;
    let versions = query!(
        "SELECT id, series_id, version, status, valid_until FROM proposals
         WHERE firm_id = {firm_id} AND opportunity_id = {id} AND ({can_manage} OR status <> 'draft')
         ORDER BY COALESCE(series_id, id) DESC, version DESC"
    )
    .select_as::<Summary>()
    .await?;
    let templates = template_choices(firm_id, &opportunity, can_manage).await?;
    let default_uf = proposals::default_uf(firm_id).await?;
    let minimums = if can_manage {
        minimums(firm_id, &opportunity.practice_area).await?
    } else {
        Vec::new()
    };
    let can_manage_settings = ProposalTemplatePolicy::manage(&user, firm_id).await;
    Ok(inertia::render(
        "Erp/Crm/Proposals/Index",
        props! {
            firm => ctx.firm, opportunity => opportunity, templates => templates, versions => versions,
            can_manage => can_manage, default_uf => default_uf, minimums => minimums,
            states => OAB_SECTIONS, can_manage_settings => can_manage_settings,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

// Read references independently so malformed fields elsewhere cannot mask a foreign ID.
#[laravel::input]
#[validate(authenticated)]
struct TemplateReference {
    template_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct PricingReference {
    pricing: Option<MinimumReference>,
}

#[laravel::input]
#[validate(authenticated)]
struct TermsReference {
    terms: Option<MinimumReference>,
}

#[laravel::input]
#[validate(authenticated)]
struct MinimumReference {
    minimum_id: Option<i64>,
}

async fn verify_minimum_reference(firm_id: i64, reference: Option<MinimumReference>) -> laravel::Result<()> {
    if let Some(id) = reference.and_then(|reference| reference.minimum_id) {
        proposals::find_minimum(firm_id, id).await?;
    }
    Ok(())
}

#[laravel::input]
#[validate(authenticated)]
struct CreateInput {
    template_id: Option<i64>,
    pricing: Option<ProposalTerms>,
}

/// The terms a new draft starts from: the chosen template's defaults, or blank terms.
async fn base_terms(
    firm_id: i64,
    template_id: Option<i64>,
    opportunity: &Opportunity,
) -> laravel::Result<ProposalTerms> {
    let Some(template_id) = template_id else {
        return Ok(ProposalTerms::default());
    };
    let template = super::proposal_settings::find_template(firm_id, template_id).await?;
    if template
        .practice_area
        .as_deref()
        .is_some_and(|area| area != opportunity.practice_area)
    {
        return Err(field_error(
            "template_id",
            "Selecione um modelo para a área desta oportunidade.",
        ));
    }
    laravel::crypt::decrypt(&template.defaults)
}

/// Layers the pricing the user entered over the starting terms, and defaults the service UF.
async fn apply_pricing(firm_id: i64, terms: &mut ProposalTerms, pricing: Option<ProposalTerms>) -> laravel::Result<()> {
    if let Some(pricing) = pricing {
        terms.fee = pricing.fee;
        terms.service_uf = pricing.service_uf;
        terms.minimum_id = pricing.minimum_id;
    }
    if terms.service_uf.is_none() {
        terms.service_uf = proposals::default_uf(firm_id).await?;
    }
    Ok(())
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, opportunity) = context(&user, id).await?;
    let firm_id = ctx.firm.id;
    user.authorize(ProposalPolicy::manage, firm_id).await?;
    if let Some(template_id) = request
        .parse::<TemplateReference>()
        .ok()
        .and_then(|input| input.template_id)
    {
        super::proposal_settings::find_template(firm_id, template_id).await?;
    }
    verify_minimum_reference(
        firm_id,
        request.parse::<PricingReference>().ok().and_then(|input| input.pricing),
    )
    .await?;
    let input: CreateInput = request.validate().await?;
    let mut terms = base_terms(firm_id, input.template_id, &opportunity).await?;
    apply_pricing(firm_id, &mut terms, input.pricing).await?;
    terms.validate_size()?;
    verify_minimum(firm_id, &terms).await?;
    let version = db::transaction(async |_| {
        proposals::lock_opportunity(firm_id, id).await?;
        proposals::create_draft(firm_id, id, user.id, &terms, None).await
    })
    .await?;
    Ok(Redirect::to(version_path(id, version)))
}

#[laravel::input]
#[validate(authenticated)]
struct TermsInput {
    terms: ProposalTerms,
}

async fn calculate(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Json<Assessment>> {
    let (ctx, opportunity) = context(&user, id).await?;
    user.authorize(ProposalPolicy::manage, ctx.firm.id).await?;
    verify_minimum_reference(
        ctx.firm.id,
        request.parse::<TermsReference>().ok().and_then(|input| input.terms),
    )
    .await?;
    let input: TermsInput = request.validate().await?;
    input.terms.validate_size()?;
    verify_minimum(ctx.firm.id, &input.terms).await?;
    let (assessment, _, _) = proposals::calculate(ctx.firm.id, &opportunity, &input.terms).await?;
    Ok(Json(assessment))
}

async fn viewable(
    user: &User,
    opportunity_id: i64,
    id: i64,
) -> laravel::Result<(FirmContext, Opportunity, Proposal, bool)> {
    let (ctx, opportunity) = context(user, opportunity_id).await?;
    let firm_id = ctx.firm.id;
    let proposal = proposals::find(firm_id, opportunity_id, id).await?;
    user.authorize(ProposalPolicy::view_any, firm_id).await?;
    let can_manage = ProposalPolicy::manage(user, firm_id).await;
    if proposal.status == "draft" && !can_manage {
        return Err(laravel::abort(404));
    }
    if proposal.status == "sent" {
        proposals::expire(firm_id, opportunity_id, proposals::today()?).await?;
        let proposal = proposals::find(firm_id, opportunity_id, id).await?;
        return Ok((ctx, opportunity, proposal, can_manage));
    }
    Ok((ctx, opportunity, proposal, can_manage))
}

/// The read-only page for an issued proposal; managers also see the issuance audit.
async fn issued_page(
    ctx: FirmContext,
    (opportunity_id, id): (i64, i64),
    opportunity: Opportunity,
    proposal: Proposal,
    terms: ProposalTerms,
    can_manage: bool,
) -> laravel::Result<Page> {
    let issuance = issuance(&proposal)?;
    let series_id = proposal.series_id.unwrap_or(proposal.id);
    let latest = query!(
        "SELECT id FROM proposals WHERE firm_id = {ctx.firm.id} AND opportunity_id = {opportunity_id}
         AND COALESCE(series_id, id) = {series_id} ORDER BY version DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await?;
    Ok(inertia::render(
        "Erp/Crm/Proposals/Show",
        props! {
            firm => ctx.firm, opportunity => opportunity, proposal => proposal, terms => terms,
            parties => &issuance["review"]["parties"],
            contractual_cents => &issuance["review"]["assessment"]["contractual_cents"],
            audit => can_manage.then_some(issuance),
            can_manage => can_manage, can_revise => can_manage && latest == Some(id),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn show(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Page> {
    let (ctx, opportunity, proposal, can_manage) = viewable(&user, opportunity_id, id).await?;
    let terms: ProposalTerms = laravel::crypt::decrypt(&proposal.terms)?;
    if proposal.status != "draft" {
        return issued_page(ctx, (opportunity_id, id), opportunity, proposal, terms, can_manage).await;
    }

    let review = proposals::review(&ctx.firm, &opportunity, proposal.created_by, &terms).await?;
    let digest = proposals::review_digest(&proposal, &opportunity, &review);
    let default_uf = proposals::default_uf(ctx.firm.id).await?;
    let minimums = minimums(ctx.firm.id, &opportunity.practice_area).await?;
    Ok(inertia::render(
        "Erp/Crm/Proposals/Edit",
        props! {
            firm => ctx.firm, opportunity => opportunity, proposal => proposal, terms => terms, review => review,
            digest => digest, default_uf => default_uf, minimums => minimums, states => OAB_SECTIONS,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn print(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Page> {
    let (_, opportunity, proposal, _) = viewable(&user, opportunity_id, id).await?;
    let issuance = issuance(&proposal)?;
    let terms: ProposalTerms = laravel::crypt::decrypt(&proposal.terms)?;
    Ok(inertia::render(
        "Erp/Crm/Proposals/Print",
        props! {
            opportunity_id => opportunity.id, proposal => proposal, terms => terms,
            parties => &issuance["review"]["parties"],
            contractual_cents => &issuance["review"]["assessment"]["contractual_cents"],
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn issuance(proposal: &Proposal) -> laravel::Result<Value> {
    let snapshot = proposal.issuance.as_deref().ok_or_else(|| laravel::abort(404))?;
    laravel::crypt::decrypt(snapshot)
}

async fn update(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = context(&user, opportunity_id).await?;
    let firm_id = ctx.firm.id;
    proposals::find(firm_id, opportunity_id, id).await?;
    user.authorize(ProposalPolicy::manage, firm_id).await?;
    verify_minimum_reference(
        firm_id,
        request.parse::<TermsReference>().ok().and_then(|input| input.terms),
    )
    .await?;
    let input: TermsInput = request.validate().await?;
    input.terms.validate_size()?;
    verify_minimum(firm_id, &input.terms).await?;
    let terms = laravel::crypt::encrypt(&input.terms)?;
    let updated = query!(
        "UPDATE proposals SET terms = {terms} WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id}
         AND id = {id} AND status = 'draft' RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if updated.is_none() {
        return Err(field_error(
            "proposal",
            "Crie uma revisão em rascunho para editar uma versão emitida.",
        ));
    }
    Ok(Redirect::to(version_path(opportunity_id, id)))
}

#[laravel::input]
#[validate(authenticated)]
struct SendInput {
    #[validate(max_length(64))]
    digest: String,
    confirmations: Vec<String>,
}

async fn send(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = context(&user, opportunity_id).await?;
    let firm_id = ctx.firm.id;
    proposals::find(firm_id, opportunity_id, id).await?;
    user.authorize(ProposalPolicy::manage, firm_id).await?;
    let input: SendInput = request.validate().await?;
    db::transaction(async |_| {
        proposals::lock_opportunity(firm_id, opportunity_id).await?;
        // A draft edit and issuance must also serialize with one another.
        query!("SELECT id FROM proposals WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND id = {id} FOR UPDATE")
            .scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let opportunity = find_opportunity(firm_id, opportunity_id).await?;
        let proposal = proposals::find(firm_id, opportunity_id, id).await?;
        let terms = laravel::crypt::decrypt(&proposal.terms)?;
        let review = proposals::review(&ctx.firm, &opportunity, proposal.created_by, &terms).await?;
        if proposals::review_digest(&proposal, &opportunity, &review) != input.digest {
            return Err(field_error("proposal", "Os dados mudaram. Atualize a página e revise as condições antes de enviar."));
        }
        proposals::issue(&proposal, user.id, proposals::today()?, &review, &input.confirmations, &terms).await
    }).await?;
    Ok(Redirect::to(version_path(opportunity_id, id)))
}

async fn revise(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let (ctx, _) = context(&user, opportunity_id).await?;
    let firm_id = ctx.firm.id;
    proposals::find(firm_id, opportunity_id, id).await?;
    user.authorize(ProposalPolicy::manage, firm_id).await?;
    let new_id = db::transaction(async |_| {
        proposals::lock_opportunity(firm_id, opportunity_id).await?;
        let source = proposals::find(firm_id, opportunity_id, id).await?;
        let terms = laravel::crypt::decrypt(&source.terms)?;
        proposals::create_draft(firm_id, opportunity_id, user.id, &terms, Some(&source)).await
    })
    .await?;
    Ok(Redirect::to(version_path(opportunity_id, new_id)))
}

async fn accept(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    resolve(user, opportunity_id, id, true).await
}

async fn reject(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    resolve(user, opportunity_id, id, false).await
}

async fn resolve(user: User, opportunity_id: i64, id: i64, accepted: bool) -> laravel::Result<Redirect> {
    let (ctx, _) = context(&user, opportunity_id).await?;
    let firm_id = ctx.firm.id;
    let proposal = proposals::find(firm_id, opportunity_id, id).await?;
    user.authorize(ProposalPolicy::manage, firm_id).await?;
    if accepted {
        crate::services::sod::enforce(
            firm_id,
            user.id,
            Some(proposal.created_by),
            crate::services::sod::SodRule::ProposalApprove,
            "Proposal",
            proposal.id,
        )
        .await?;
    }
    let today = proposals::today()?;
    proposals::expire(firm_id, opportunity_id, today).await?;
    db::transaction(async |_| proposals::resolve(&proposal, user.id, today, accepted).await).await?;
    Ok(Redirect::to(version_path(opportunity_id, id)))
}

async fn minimums(firm_id: i64, area: &str) -> laravel::Result<Vec<SeccionalFeeMinimum>> {
    query!(
        "SELECT * FROM seccional_fee_minimums WHERE firm_id = {firm_id}
          AND (practice_area IS NULL OR practice_area = {area}) ORDER BY uf, service, id"
    )
    .select_as::<SeccionalFeeMinimum>()
    .await
}

async fn verify_minimum(firm_id: i64, terms: &ProposalTerms) -> laravel::Result<()> {
    if let Some(id) = terms.minimum_id {
        proposals::find_minimum(firm_id, id).await?;
    }
    Ok(())
}
