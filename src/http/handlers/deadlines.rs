use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline::{NewDeadline, court_calendar, court_for, create_deadline_for_case};
use crate::models::{Deadline, DeadlinePolicy, FirmUser, LegalCase, User};
use crate::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, TriggerKind, add_business_days,
};

const FIRM_TIMEZONE: &str = "America/Sao_Paulo";
const UPCOMING_BUSINESS_DAYS: u32 = 5;
/// Case statuses that no longer accept new deadlines in the form (#23: active, suspended, closed, archived).
const CLOSED_CASE_STATUSES: [&str; 2] = ["closed", "archived"];

#[laravel::query]
#[derive(Serialize)]
pub struct DeadlineFilters {
    pub assignee_id: Option<i64>,
    pub legal_case_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreDeadlineInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(required.message("Selecione o tipo de prazo."))]
    pub kind: DeadlineKind,
    #[validate(required.message("Selecione o marco inicial."))]
    pub trigger_kind: TriggerKind,
    #[validate(required.message("Informe a data do marco inicial."))]
    pub trigger_date: civil::Date,
    #[validate(
        required.message("Informe a duração do prazo."),
        min_value(1).message("A duração deve ser de pelo menos 1."),
        max_value(3650).message("A duração deve ser de no máximo 3650.")
    )]
    pub length: u32,
    #[validate(required.message("Selecione a unidade."))]
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    pub assignee_id: Option<i64>,
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

#[derive(Serialize)]
struct DeadlineRow {
    id: i64,
    title: String,
    kind: String,
    legal_case_id: i64,
    case_title: String,
    case_number: Option<String>,
    assignee_name: Option<String>,
    soft_deadline: civil::Date,
    fatal_deadline: civil::Date,
    urgency: &'static str,
    calculation: Option<serde_json::Value>,
}

#[derive(Serialize)]
pub struct CaseOption {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub court_ref: Option<String>,
    pub status: String,
}

#[derive(Serialize)]
pub struct MemberOption {
    pub id: i64,
    pub name: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<DeadlineFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::view_any, ctx.firm.id).await?;

    let mut query = Deadline::query().filter(
        Deadline::firm_id.eq(ctx.firm.id)
            & Deadline::completed_at.is_null()
            & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user.id, ctx.firm.id)),
    );
    if let Some(assignee_id) = filters.assignee_id {
        query = query.filter(Deadline::assignee_id.eq(assignee_id));
    }
    if let Some(legal_case_id) = filters.legal_case_id {
        query = query.filter(Deadline::legal_case_id.eq(legal_case_id));
    }
    let deadlines = query
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(500)
        .get()
        .await?;

    let cases = firm_cases(&user, ctx.firm.id).await?;
    let members = firm_members(ctx.firm.id).await?;
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    let calendar = court_calendar();

    let rows = deadlines
        .into_iter()
        .map(|deadline| {
            let case = cases.iter().find(|c| c.id == deadline.legal_case_id);
            let court = deadline
                .court_ref
                .as_deref()
                .and_then(CourtRef::parse)
                .unwrap_or_default();
            let horizon = add_business_days(&calendar, &court, today, UPCOMING_BUSINESS_DAYS).unwrap_or(today);

            DeadlineRow {
                id: deadline.id,
                title: deadline.title,
                kind: deadline.kind,
                legal_case_id: deadline.legal_case_id,
                case_title: case.map(|c| c.title.clone()).unwrap_or_default(),
                case_number: case.and_then(|c| c.case_number.clone()),
                assignee_name: deadline
                    .assignee_id
                    .and_then(|id| members.iter().find(|m| m.id == id))
                    .map(|m| m.name.clone()),
                soft_deadline: deadline.soft_deadline,
                fatal_deadline: deadline.fatal_deadline,
                urgency: urgency(deadline.fatal_deadline, today, horizon),
                calculation: deadline.calculation,
            }
        })
        .collect::<Vec<_>>();

    let can_manage = DeadlinePolicy::create(&user, ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/Deadlines/Index",
        props! {
            firm => ctx.firm,
            deadlines => rows,
            cases => cases,
            members => members,
            filters => filters,
            today => today,
            can_manage => can_manage,
        },
    )
    .without_ssr())
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let cases: Vec<CaseOption> = firm_cases(&user, ctx.firm.id)
        .await?
        .into_iter()
        .filter(|c| !CLOSED_CASE_STATUSES.contains(&c.status.as_str()))
        .collect();
    let members = firm_members(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Deadlines/Create",
        props! {
            firm => ctx.firm,
            cases => cases,
            members => members,
        },
    )
    .without_ssr())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreDeadlineInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let legal_case = find_firm_case(&user, ctx.firm.id, input.legal_case_id).await?;
    let request = deadline_request(&input, &legal_case).await?;

    if let Some(assignee_id) = input.assignee_id
        && FirmUser::active_in_firm(assignee_id, ctx.firm.id).await?.is_none()
    {
        let mut errors = InvalidInput::new();
        errors.add("assignee_id", "Selecione um responsável ativo do escritório.");
        return Err(errors.into());
    }

    create_deadline_for_case(
        &legal_case,
        &user,
        NewDeadline {
            title: input.title,
            assignee_id: input.assignee_id,
            request,
        },
    )
    .await?;

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Prazo cadastrado com sucesso."))
}

/// The firm's case with this id if the user may see it (sealed cases, #28), or 404 so it is never revealed.
pub async fn find_firm_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    LegalCase::find_visible(user.id, firm_id, case_id).await
}

/// Builds the engine request, validating the optional court reference (`J.TR`).
pub async fn deadline_request(input: &StoreDeadlineInput, legal_case: &LegalCase) -> laravel::Result<DeadlineRequest> {
    let explicit_court = input.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(code) = explicit_court
        && CourtRef::parse(code).is_none()
    {
        let mut errors = InvalidInput::new();
        errors.add(
            "court_ref",
            "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        );
        return Err(errors.into());
    }

    Ok(DeadlineRequest {
        kind: input.kind,
        trigger_kind: input.trigger_kind,
        trigger_date: input.trigger_date,
        length: input.length,
        unit: input.unit,
        doubled_reason: input.doubled_reason,
        court: court_for(explicit_court, legal_case),
        soft_offset_days: input.soft_offset_days,
    })
}

/// The firm's cases this user may see (sealed cases only for their allow-list, #28), by title.
pub async fn firm_cases(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?;

    let mut options: Vec<CaseOption> = cases
        .into_iter()
        .map(|c| {
            let text = c.text();
            CaseOption {
                court_ref: text
                    .case_number
                    .as_deref()
                    .and_then(CourtRef::parse)
                    .and_then(|r| r.code()),
                id: c.id,
                title: text.title,
                case_number: text.case_number,
                status: c.status,
            }
        })
        .collect();
    options.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));

    Ok(options)
}

pub async fn firm_members(firm_id: i64) -> laravel::Result<Vec<MemberOption>> {
    let memberships = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .order_by(FirmUser::id.asc())
        .get()
        .await?;

    let mut members = Vec::with_capacity(memberships.len());
    for membership in memberships {
        let member = User::find_or_fail(membership.user_id).await?;
        members.push(MemberOption {
            id: member.id,
            name: member.name,
        });
    }

    Ok(members)
}

fn urgency(fatal: civil::Date, today: civil::Date, horizon: civil::Date) -> &'static str {
    if fatal < today {
        "overdue"
    } else if fatal == today {
        "today"
    } else if fatal <= horizon {
        "upcoming"
    } else {
        "later"
    }
}
