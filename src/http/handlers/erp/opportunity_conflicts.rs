use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::db::{self, query};
use laravel::prelude::*;
use serde_json::json;

use super::frequent_parties::{self, MarkInput};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::services::crm_conflicts::{self, MIN_JUSTIFICATION, STALE_MESSAGE};
use crate::services::crm_funnel::{field_error, find_opportunity, lock_funnel};
use crate::support::br_documents::{parse_cnpj, parse_cpf};

const REOPEN_MESSAGE: &str = "Reabra a oportunidade antes de alterar as partes contrárias.";

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/funil/oportunidades/{id}/partes-contrarias", index);
    route.post("/erp/crm/funil/oportunidades/{id}/partes-contrarias", store);
    route.delete(
        "/erp/crm/funil/oportunidades/{id}/partes-contrarias/{party_id}",
        destroy,
    );
    route.post("/erp/crm/funil/oportunidades/{id}/verificacoes-de-conflito", check);
    route.post("/erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito", clear);
    route.post("/erp/crm/funil/oportunidades/{id}/partes-frequentes", mark_party);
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
        if opportunity.status != "open" {
            return Ok(json_response(StatusCode::CONFLICT, json!({"message": REOPEN_MESSAGE})));
        }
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
        Box::pin(checked_state(&opportunity, &user)).await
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
        if opportunity.status != "open" {
            return Ok(json_response(StatusCode::CONFLICT, json!({"message": REOPEN_MESSAGE})));
        }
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
    db::transaction(async |tx| clear_tx(tx, &user, firm_id, id, request).await).await
}

async fn mark_party(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<MarkInput>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        let opportunity = lock_to_decide(tx, &user, firm_id, id).await?;
        let screening = crm_conflicts::screen(&opportunity, &user, false).await?;
        if let Some(message) = frequent_parties::mark(firm_id, &user, &screening.report, &input).await? {
            return Ok(json_response(StatusCode::CONFLICT, json!({"message": message})));
        }
        checked_state(&opportunity, &user).await
    })
    .await
}

/// The opportunity, locked, for a decision that only who may clear its conflicts takes.
async fn lock_to_decide(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    id: i64,
) -> laravel::Result<Opportunity> {
    lock_funnel(tx, firm_id).await?;
    // ADR 0023: firm, membership, opportunity. Reassignment and demotion lock membership before opportunity.
    let member = tx
        .query("SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(user.id)
        .scalar::<i64>()
        .await?;
    let opportunity = Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm_id) & Opportunity::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    if member.is_none() {
        return Err(laravel::abort(403));
    }
    user.authorize(OpportunityPolicy::clear_conflicts, &opportunity).await?;
    Ok(opportunity)
}

/// Runs inside the transaction: checks the actor and the justification, then clears the conflicts.
async fn clear_tx(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    id: i64,
    request: Request,
) -> laravel::Result<Response> {
    let opportunity = lock_to_decide(tx, user, firm_id, id).await?;
    let input: ClearanceInput = request.validate().await?;
    let justification = input.justification.trim();
    if justification.chars().count() < MIN_JUSTIFICATION {
        return Err(field_error(
            "justification",
            "Informe uma justificativa com pelo menos 20 caracteres.",
        ));
    }
    screen_and_record(&opportunity, user, &input.snapshot, justification).await
}

/// Screens the opportunity again and records the clearance, unless the screen is blocked or stale.
async fn screen_and_record(
    opportunity: &Opportunity,
    user: &User,
    snapshot: &str,
    justification: &str,
) -> laravel::Result<Response> {
    let screening = crm_conflicts::screen(opportunity, user, false).await?;
    if let Some(message) = screening.report.message {
        return Ok(json_response(StatusCode::CONFLICT, json!({"message": message})));
    }
    if !screening.report.can_clear || screening.report.snapshot != snapshot {
        return Ok(json_response(StatusCode::CONFLICT, json!({"message": STALE_MESSAGE})));
    }
    let report = crm_conflicts::record_clearance(opportunity, user, screening, justification).await?;
    report_state(opportunity, user, report).await
}

async fn checked_state(opportunity: &Opportunity, actor: &User) -> laravel::Result<Response> {
    let screening = crm_conflicts::screen(opportunity, actor, false).await?;
    report_state(opportunity, actor, screening.report).await
}

async fn report_state(
    opportunity: &Opportunity,
    actor: &User,
    report: crm_conflicts::Report,
) -> laravel::Result<Response> {
    report.record_disclosures(opportunity.firm_id, actor.id).await?;
    state(opportunity, Some(report)).await
}

async fn state(opportunity: &Opportunity, report: Option<crm_conflicts::Report>) -> laravel::Result<Response> {
    let parties = crm_conflicts::parties(opportunity.firm_id, opportunity.id).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"parties": parties, "report": report, "editable": opportunity.status == "open"}),
    ))
}

pub(super) fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).with_header("cache-control", "private, no-store")
}
