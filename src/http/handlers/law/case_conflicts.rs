//! The conflict check of a registered case (#519, ADR 0025): check it again, and clear the matches with a reason. The
//! dossier shows the stored status; the matches themselves are read here, on demand, because they name other clients.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::erp::frequent_parties::{self, MarkInput};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, User};
use crate::services::crm_conflicts::{self, MIN_JUSTIFICATION, STALE_MESSAGE};
use crate::services::crm_funnel::{field_error, lock_funnel};

pub fn routes(route: &mut Router) {
    route.post("/erp/juridico/cases/{id}/verificacoes-de-conflito", check);
    route.post("/erp/juridico/cases/{id}/liberacoes-de-conflito", clear);
    route.post("/erp/juridico/cases/{id}/partes-frequentes", mark_party);
}

async fn check(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let legal_case = LegalCase::find_visible(user.id, firm_id, id).await?;
        user.authorize(LegalCasePolicy::update, &legal_case).await?;
        let report = Box::pin(crm_conflicts::check_case(&legal_case, &user)).await?;
        report_state(&legal_case, &user, report).await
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
    Valid(input): Valid<ClearanceInput>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        let legal_case = lock_case(tx, &user, firm_id, id).await?;
        user.authorize(LegalCasePolicy::clear_conflicts, &legal_case).await?;
        let justification = input.justification.trim();
        if justification.chars().count() < MIN_JUSTIFICATION {
            return Err(field_error(
                "justification",
                "Informe uma justificativa com pelo menos 20 caracteres.",
            ));
        }
        Box::pin(screen_and_record(&legal_case, &user, &input.snapshot, justification)).await
    })
    .await
}

async fn mark_party(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<MarkInput>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        let legal_case = lock_case(tx, &user, firm_id, id).await?;
        user.authorize(LegalCasePolicy::clear_conflicts, &legal_case).await?;
        let screening = crm_conflicts::screen(&legal_case, &user, false).await?;
        if let Some(message) = frequent_parties::mark(firm_id, &user, &screening.report, &input).await? {
            return Ok(json_response(StatusCode::CONFLICT, json!({"message": message})));
        }
        let report = Box::pin(crm_conflicts::check_case(&legal_case, &user)).await?;
        report_state(&legal_case, &user, report).await
    })
    .await
}

/// ADR 0023: firm, membership, then the case, so a demotion or a new responsible lawyer never passes a clearance.
async fn lock_case(tx: &mut db::Transaction<'_>, user: &User, firm_id: i64, id: i64) -> laravel::Result<LegalCase> {
    lock_funnel(tx, firm_id).await?;
    let member = tx
        .query("SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(user.id)
        .scalar::<i64>()
        .await?;
    if member.is_none() {
        return Err(laravel::abort(403));
    }
    tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(id)
        .scalar::<i64>()
        .await?;
    LegalCase::find_visible(user.id, firm_id, id).await
}

/// Checks the case again and records the clearance, unless the check is incomplete or the matches changed.
async fn screen_and_record(
    legal_case: &LegalCase,
    user: &User,
    snapshot: &str,
    justification: &str,
) -> laravel::Result<Response> {
    let screening = crm_conflicts::screen(legal_case, user, false).await?;
    let report = &screening.report;
    if let Some(message) = report.message {
        return Ok(json_response(StatusCode::CONFLICT, json!({"message": message})));
    }
    if !report.can_clear || report.snapshot != snapshot {
        return Ok(json_response(StatusCode::CONFLICT, json!({"message": STALE_MESSAGE})));
    }
    let report = crm_conflicts::record_clearance(legal_case, user, screening, justification).await?;
    crm_conflicts::save_status(legal_case, Some(report.case_status())).await?;
    report_state(legal_case, user, Some(report)).await
}

/// `report` is `null` for a case that names neither a client nor an opposing party.
async fn report_state(
    legal_case: &LegalCase,
    user: &User,
    report: Option<crm_conflicts::Report>,
) -> laravel::Result<Response> {
    if let Some(report) = &report {
        report.record_disclosures(legal_case.firm_id, user.id).await?;
    }
    let status = report.as_ref().map(crm_conflicts::Report::case_status);
    Ok(json_response(
        StatusCode::OK,
        json!({"status": status, "report": report}),
    ))
}

fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).with_header("cache-control", "private, no-store")
}
