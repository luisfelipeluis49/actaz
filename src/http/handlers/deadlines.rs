use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::models::court::court_options;
use crate::models::deadline::{NewDeadline, court_calendar, court_for, create_deadline_for_case};
use crate::models::deadline_review::{DeadlineReview, proposal_calculation};
use crate::models::deadline_workflow::{WorkflowStatus, status_condition as workflow_status_condition};
use crate::models::{Deadline, DeadlinePolicy, FirmUser, LegalCase, User};
use crate::support::deadlines::{
    AlternateTrigger, Calculation, CourtCalendar, CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit,
    STF_SEGMENT, SubstantiveNature, TriggerKind, add_business_days,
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
    /// Work workflow status (#29).
    pub workflow_status: Option<WorkflowStatus>,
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
    /// Substantive deadlines only (#98): judicial (filing a case) or extrajudicial. Empty means judicial.
    pub substantive_nature: Option<SubstantiveNature>,
    /// The portal intimation of the same act (#103, F3): both or neither.
    pub alternate_trigger_kind: Option<TriggerKind>,
    pub alternate_trigger_date: Option<civil::Date>,
    /// STF only (#104, H2): the party has the prerogative of personal intimation (Res. STF 700/2020, art. 3º).
    pub personal_intimation: Option<bool>,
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
    workflow_status: WorkflowStatus,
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

async fn open_deadlines(user: &User, firm_id: i64, filters: &DeadlineFilters) -> laravel::Result<Vec<Deadline>> {
    let mut query = Deadline::query().filter(
        Deadline::firm_id.eq(firm_id)
            & Deadline::completed_at.is_null()
            & Deadline::cancelled_at.is_null()
            & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id)),
    );
    if let Some(assignee_id) = filters.assignee_id {
        query = query.filter(Deadline::assignee_id.eq(assignee_id));
    }
    if let Some(legal_case_id) = filters.legal_case_id {
        query = query.filter(Deadline::legal_case_id.eq(legal_case_id));
    }
    if let Some(status) = filters.workflow_status {
        query = query.filter(workflow_status_condition(status));
    }
    query
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(500)
        .get()
        .await
}

fn deadline_row(
    deadline: Deadline,
    case: Option<&CaseOption>,
    members: &[MemberOption],
    today: civil::Date,
    horizon: civil::Date,
) -> DeadlineRow {
    DeadlineRow {
        workflow_status: deadline.workflow(),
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
}

/// The list rows, each with its urgency against the court calendar of its court (loaded once per court).
async fn deadline_rows(
    firm_id: i64,
    deadlines: Vec<Deadline>,
    cases: &[CaseOption],
    members: &[MemberOption],
    today: civil::Date,
) -> laravel::Result<Vec<DeadlineRow>> {
    let mut calendars: HashMap<Option<String>, CourtCalendar> = HashMap::new();
    let mut rows = Vec::with_capacity(deadlines.len());
    for deadline in deadlines {
        let case = cases.iter().find(|c| c.id == deadline.legal_case_id);
        let court = deadline
            .court_ref
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default();
        let calendar = match calendars.entry(deadline.court_ref.clone()) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => slot.insert(court_calendar(firm_id, &court, today).await?),
        };
        let horizon = add_business_days(calendar, &court, today, UPCOMING_BUSINESS_DAYS).unwrap_or(today);

        rows.push(deadline_row(deadline, case, members, today, horizon));
    }
    Ok(rows)
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<DeadlineFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::view_any, ctx.firm.id).await?;

    let deadlines = open_deadlines(&user, ctx.firm.id, &filters).await?;
    let cases = firm_cases(&user, ctx.firm.id).await?;
    let members = firm_members(ctx.firm.id).await?;
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    let rows = deadline_rows(ctx.firm.id, deadlines, &cases, &members, today).await?;
    let reviews = review_rows(ctx.firm.id, &cases).await?;

    let can_manage = DeadlinePolicy::create(&user, ctx.firm.id).await;
    let publication_reviews = crate::http::handlers::law::publication_reviews::pending_rows(&user, ctx.firm.id).await?;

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
            reviews => reviews,
            publication_reviews => publication_reviews,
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
    let courts = court_options().await?;

    Ok(inertia::render(
        "Erp/Law/Deadlines/Create",
        props! {
            firm => ctx.firm,
            cases => cases,
            members => members,
            courts => courts,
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

    let deadline = create_deadline_for_case(
        &legal_case,
        &user,
        NewDeadline {
            title: input.title,
            assignee_id: input.assignee_id,
            request,
        },
    )
    .await?;
    notify_deadline_created(&deadline, &legal_case, user.id, input.assignee_id).await?;

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Prazo cadastrado com sucesso."))
}

async fn notify_deadline_created(
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor_id: i64,
    assignee_id: Option<i64>,
) -> laravel::Result<()> {
    crate::services::webhooks_outbound::enqueue_event(
        legal_case.firm_id,
        crate::services::webhooks_outbound::EVENT_DEADLINE_CREATED,
        "deadline",
        deadline.id,
        legal_case.is_sealed,
    )
    .await?;
    if let Some(assignee_id) = assignee_id {
        crate::services::notifications::events::notify_deadline_assigned(deadline, legal_case, actor_id, assignee_id)
            .await?;
    }
    Ok(())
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

    let alternate_trigger = alternate_trigger(input.alternate_trigger_kind, input.alternate_trigger_date)
        .map_err(|(field, message)| field_invalid(field, message))?;
    let court = court_for(explicit_court, legal_case);
    if let Some(message) = stf_channel_error(
        &court,
        input.trigger_kind,
        alternate_trigger,
        input.personal_intimation.unwrap_or(false),
    ) {
        return Err(field_invalid("trigger_kind", message));
    }

    Ok(DeadlineRequest {
        kind: input.kind,
        trigger_kind: input.trigger_kind,
        trigger_date: input.trigger_date,
        length: input.length,
        unit: input.unit,
        doubled_reason: input.doubled_reason,
        substantive_nature: (input.kind == DeadlineKind::Substantive)
            .then(|| input.substantive_nature.unwrap_or_default()),
        court,
        soft_offset_days: input.soft_offset_days,
        alternate_trigger,
    })
}

fn field_invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message.to_string());
    errors.into()
}

/// The portal intimation of the same act (#103, F3) from the form: both fields or neither.
pub fn alternate_trigger(
    kind: Option<TriggerKind>,
    date: Option<civil::Date>,
) -> Result<Option<AlternateTrigger>, (&'static str, &'static str)> {
    match (kind, date) {
        (None, None) => Ok(None),
        (Some(kind), Some(date)) if kind.is_portal() => Ok(Some(AlternateTrigger { kind, date })),
        (Some(_), Some(_)) => Err((
            "alternate_trigger_kind",
            "Escolha uma intimação pelo portal: consulta, intimação tácita ou citação eletrônica confirmada.",
        )),
        (Some(_), None) => Err(("alternate_trigger_date", "Informe a data da intimação pelo portal.")),
        (None, Some(_)) => Err(("alternate_trigger_kind", "Escolha o tipo da intimação pelo portal.")),
    }
}

/// #104, H2 (Res. STF 700/2020, art. 3º §§1º–2º): at the STF a private party's deadline runs from the DJe
/// publication; electronic intimation and tacit ciência are only for a party with the prerogative of personal
/// intimation, which the user must state.
pub fn stf_channel_error(
    court: &CourtRef,
    trigger_kind: TriggerKind,
    alternate: Option<AlternateTrigger>,
    personal_intimation: bool,
) -> Option<&'static str> {
    let portal = trigger_kind.is_portal() || alternate.is_some();
    (court.segment == Some(STF_SEGMENT) && portal && !personal_intimation).then_some(
        "No STF, o prazo do advogado particular corre da publicação no DJe (Res. STF 700/2020, art. 3º). Para usar \
         intimação eletrônica ou ciência tácita, indique que a parte tem prerrogativa de intimação pessoal.",
    )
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
    options.sort_by_cached_key(|c| (c.title.to_lowercase(), c.id));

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

/// A pending recalculation proposal shown on the Prazos page (#25).
#[derive(Serialize)]
struct ReviewRow {
    id: i64,
    deadline_id: i64,
    deadline_title: String,
    case_label: String,
    previous_fatal_deadline: civil::Date,
    proposed_fatal_deadline: civil::Date,
    previous_soft_deadline: civil::Date,
    proposed_soft_deadline: civil::Date,
    reason: String,
    calculation: Option<Calculation>,
}

async fn review_rows(firm_id: i64, cases: &[CaseOption]) -> laravel::Result<Vec<ReviewRow>> {
    let mut rows = Vec::new();
    for review in DeadlineReview::pending_for_firm(firm_id).await? {
        let Some(deadline) = Deadline::query()
            .filter(Deadline::id.eq(review.deadline_id) & Deadline::firm_id.eq(firm_id))
            .first()
            .await?
        else {
            continue;
        };
        let case = cases.iter().find(|c| c.id == deadline.legal_case_id);
        rows.push(ReviewRow {
            id: review.id,
            deadline_id: deadline.id,
            deadline_title: deadline.title,
            case_label: case
                .map(|c| c.case_number.clone().unwrap_or_else(|| c.title.clone()))
                .unwrap_or_default(),
            previous_fatal_deadline: review.previous_fatal_deadline,
            proposed_fatal_deadline: review.proposed_fatal_deadline,
            previous_soft_deadline: review.previous_soft_deadline,
            proposed_soft_deadline: review.proposed_soft_deadline,
            calculation: proposal_calculation(&review),
            reason: review.reason,
        });
    }
    Ok(rows)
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
