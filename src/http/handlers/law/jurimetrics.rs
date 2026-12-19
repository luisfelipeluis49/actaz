//! Jurimetrics page (#71, ADR 0071): the firm's own outcome history, and an empirical estimate for one open case.
//! `jurimetria.ver` gates the page before the query string is read. Everything comes from cases the viewer may see;
//! groups under five cases are dropped; an estimate needs ten similar cases decided on the merits. Statistics only:
//! no model, no LLM, and nothing here is legal advice.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::legal_case::CLIENT_POLOS;
use crate::models::profile::FirmUserPolicy;
use crate::models::{LegalCase, User};
use crate::services::crm_funnel::field_error;
use crate::services::jurimetrics::{self, Estimate};
use crate::services::reports::{self, ReportQuery};

const MAX_OPEN_CASES: u64 = 300;

#[laravel::query]
pub struct JurimetricsQuery {
    /// `AAAA-MM`, inclusive. Defaults to the 12 months ending in `ate`.
    pub de: Option<String>,
    /// `AAAA-MM`, inclusive. Defaults to the current month.
    pub ate: Option<String>,
    /// A firm member's user id.
    pub responsavel: Option<String>,
    /// Client's side (polo): `ativo`, `passivo`, or `terceiro`.
    pub polo: Option<String>,
    /// An open case to estimate.
    pub processo: Option<String>,
}

/// An open case offered in the estimate picker. The title is the stored column, which is the neutral placeholder for
/// a sealed case; the real sealed text is never read here.
#[derive(Serialize)]
struct OpenCase {
    id: i64,
    title: String,
    practice_area: Option<String>,
    court: Option<String>,
    client_polo: Option<String>,
}

#[derive(Serialize)]
struct EstimateView {
    case_id: i64,
    /// `None` means "amostra insuficiente": no figure of any kind is sent.
    estimate: Option<Estimate>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(raw): Query<JurimetricsQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FirmUserPolicy::view_jurimetrics, firm_id).await?;

    let (period, responsible, polo) = parse_filters(&raw)?;

    let all_facts = jurimetrics::load_facts(user.id, firm_id).await?;
    let members = reports::members(firm_id).await?;
    let names = members.iter().cloned().collect();

    let estimate = requested_estimate(&user, firm_id, raw.processo.as_deref(), &all_facts).await?;
    let open_cases = open_cases(&user, firm_id).await?;
    let facts = jurimetrics::filter(all_facts, period.from, period.until, responsible, polo.as_deref());
    let overview = jurimetrics::overview(&facts, &names);

    let members = member_options(members);
    Ok(inertia::render(
        "Erp/Law/Jurimetria/Index",
        props! {
            firm => ctx.firm,
            filters => filters_json(&period, responsible, polo.as_deref(), estimate.as_ref()),
            members => members,
            client_polos => CLIENT_POLOS,
            overview => overview,
            open_cases => open_cases,
            estimate => estimate,
            min_cell => jurimetrics::MIN_CELL,
            min_sample => jurimetrics::MIN_SAMPLE,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn filters_json(
    period: &reports::Period,
    responsible: Option<i64>,
    polo: Option<&str>,
    estimate: Option<&EstimateView>,
) -> serde_json::Value {
    json!({
        "de": period.filters.de(),
        "ate": period.filters.ate(),
        "responsavel": responsible,
        "polo": polo,
        "processo": estimate.map(|view| view.case_id),
    })
}

fn parse_filters(raw: &JurimetricsQuery) -> laravel::Result<(reports::Period, Option<i64>, Option<String>)> {
    let report_query = ReportQuery {
        de: raw.de.clone(),
        ate: raw.ate.clone(),
        responsavel: raw.responsavel.clone(),
        aba: None,
    };
    let period = reports::parse_period(&report_query, crate::services::crm_reports::current_month()?)?;
    let responsible = reports::parse_responsible(&report_query)?;
    let polo = parse_polo(raw.polo.as_deref())?;
    Ok((period, responsible, polo))
}

fn parse_polo(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if CLIENT_POLOS.contains(&value) {
        Ok(Some(value.to_owned()))
    } else {
        Err(field_error("polo", "Selecione um polo válido."))
    }
}

async fn requested_estimate(
    user: &User,
    firm_id: i64,
    processo: Option<&str>,
    facts: &[jurimetrics::Fact],
) -> laravel::Result<Option<EstimateView>> {
    let Some(text) = processo else {
        return Ok(None);
    };
    let case_id = text
        .parse::<i64>()
        .map_err(|_| field_error("processo", "Selecione um processo válido."))?;
    Ok(Some(estimate_for(user, firm_id, case_id, facts).await?))
}

fn member_options(members: Vec<(i64, String)>) -> Vec<serde_json::Value> {
    members
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect()
}

/// The estimate for one open case. A case the viewer may not see, another firm's or a missing one is a 404 before any
/// number is computed, so the page never tells a sealed case from one that does not exist.
async fn estimate_for(
    user: &User,
    firm_id: i64,
    case_id: i64,
    facts: &[jurimetrics::Fact],
) -> laravel::Result<EstimateView> {
    let legal_case = LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::disclosure_visibility(user.id, firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !matches!(legal_case.status.as_str(), "active" | "suspended") {
        return Err(field_error(
            "processo",
            "A estimativa vale apenas para processos em andamento.",
        ));
    }
    Ok(EstimateView {
        case_id,
        estimate: jurimetrics::estimate(
            facts,
            case_id,
            legal_case.practice_area.as_deref(),
            legal_case.court.as_deref(),
            legal_case.client_polo.as_deref(),
        ),
    })
}

async fn open_cases(user: &User, firm_id: i64) -> laravel::Result<Vec<OpenCase>> {
    Ok(LegalCase::query()
        .filter(
            LegalCase::disclosure_visibility(user.id, firm_id)
                & LegalCase::status.is_in(["active", "suspended"])
                & LegalCase::outcome.is_null(),
        )
        .order_by(LegalCase::id.desc())
        .limit(MAX_OPEN_CASES)
        .get()
        .await?
        .into_iter()
        .map(|case| OpenCase {
            id: case.id,
            title: case.title,
            practice_area: case.practice_area,
            court: case.court,
            client_polo: case.client_polo,
        })
        .collect())
}
