use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::db::{self, query};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::services::crm_conflicts::{self, STALE_MESSAGE};
use crate::services::crm_funnel::{field_error, find_opportunity, lock_funnel};
use crate::support::br_documents::{parse_cnpj, parse_cpf};

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/funil/oportunidades/{id}/partes-contrarias", index);
    route.post("/erp/crm/funil/oportunidades/{id}/partes-contrarias", store);
    route.delete(
        "/erp/crm/funil/oportunidades/{id}/partes-contrarias/{party_id}",
        destroy,
    );
    route.post("/erp/crm/funil/oportunidades/{id}/verificacoes-de-conflito", check);
    route.post("/erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito", clear);
}

async fn index(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let opportunity = find_opportunity(ctx.firm.id, id).await?;
    user.authorize(OpportunityPolicy::manage_conflicts, ctx.firm.id).await?;
    state(&opportunity, None).await
}

#[laravel::input]
#[validate(authenticated)]
struct PartyInput {
    #[validate(required.message("Informe o nome da parte contrária."), max_length(255).message("Use até :max caracteres."))]
    party_name: String,
    #[validate(max_length(24).message("Informe um CPF ou CNPJ válido."))]
    document: Option<String>,
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let opportunity = find_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::manage_conflicts, firm_id).await?;
        let input: PartyInput = request.validate().await?;
        let name = input.party_name.trim();
        let name_key = crm_conflicts::normalize_name(name);
        if name_key.is_empty() {
            return Err(field_error("party_name", "Informe um nome além do tipo de empresa."));
        }
        let (document, document_index) = match input.document.as_deref().filter(|value| !value.trim().is_empty()) {
            Some(value) => {
                let digits = parse_cpf(value).or_else(|| parse_cnpj(value))
                    .ok_or_else(|| field_error("document", "Informe um CPF ou CNPJ válido."))?;
                (Some(crypt::encrypt_string(&digits)?), Some(crm_conflicts::document_index(firm_id, &digits)?))
            }
            None => (None, None),
        };
        query!("INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
            VALUES ({firm_id}, {id}, {name}, {name_key}, {document}, {document_index})").insert().await?;
        checked_state(&opportunity, &user).await
    }).await
}

async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((id, party_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let opportunity = find_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::manage_conflicts, firm_id).await?;
        let removed = query!(
            "DELETE FROM opportunity_opposing_parties
            WHERE firm_id = {firm_id} AND opportunity_id = {id} AND id = {party_id}"
        )
        .delete()
        .await?;
        if removed == 0 {
            return Err(laravel::abort(404));
        }
        checked_state(&opportunity, &user).await
    })
    .await
}

async fn check(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let opportunity = find_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::manage_conflicts, firm_id).await?;
        checked_state(&opportunity, &user).await
    })
    .await
}

#[laravel::input]
#[validate(authenticated)]
struct ClearanceInput {
    #[validate(max_length(64))]
    snapshot: String,
    #[validate(max_length(2000).message("Use até :max caracteres."))]
    justification: String,
}

async fn clear(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let opportunity = find_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::clear_conflicts, &opportunity).await?;
        let input: ClearanceInput = request.validate().await?;
        let justification = input.justification.trim();
        if justification.chars().count() < 20 {
            return Err(field_error(
                "justification",
                "Informe uma justificativa com pelo menos 20 caracteres.",
            ));
        }
        let screening = crm_conflicts::screen(&opportunity, &user, false).await?;
        if !screening.report.unresolved || screening.report.snapshot != input.snapshot {
            return Ok(json_response(StatusCode::CONFLICT, json!({"message": STALE_MESSAGE})));
        }
        let report = crm_conflicts::record_clearance(&opportunity, &user, screening, justification).await?;
        state(&opportunity, Some(report)).await
    })
    .await
}

async fn checked_state(opportunity: &Opportunity, actor: &User) -> laravel::Result<Response> {
    let screening = crm_conflicts::screen(opportunity, actor, false).await?;
    state(opportunity, Some(screening.report)).await
}

async fn state(opportunity: &Opportunity, report: Option<crm_conflicts::Report>) -> laravel::Result<Response> {
    let parties = crm_conflicts::parties(opportunity.firm_id, opportunity.id).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"parties": parties, "report": report}),
    ))
}

pub(super) fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).with_header("cache-control", "private, no-store")
}
