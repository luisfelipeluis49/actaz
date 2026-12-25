mod facts;
mod urgency;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

pub use facts::{StoreDeadlineInput, alternate_trigger, deadline_request, stf_channel_error};
pub use urgency::{Urgency, UrgencyScale};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_court::{CourtDirectory, answered_place, remember_place};
use crate::models::court::court_options;
use crate::models::deadline::NewDeadline;
use crate::models::deadline_review::DeadlineReview;
use crate::models::deadline_workflow::{WorkflowStatus, status_condition as workflow_status_condition};
use crate::models::{Deadline, DeadlinePolicy, FirmUser, LegalCase, User};
use crate::services::criminal_recount::{Recount, civil_counts_in_criminal_cases};
use crate::services::deadline_assignees::stranded;
use crate::services::deadline_creation::{create_assigned, recess_answered};
use crate::support::legal_notes::{shown_calculation, shown_citation};

const FIRM_TIMEZONE: &str = "America/Sao_Paulo";
/// Case statuses that no longer accept new deadlines in the form (#23: active, suspended, closed, archived).
const CLOSED_CASE_STATUSES: [&str; 2] = ["closed", "archived"];

#[laravel::query]
#[derive(Serialize)]
pub struct DeadlineFilters {
    pub assignee_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    /// Work workflow status (#29).
    pub workflow_status: Option<WorkflowStatus>,
    /// Only the deadlines nobody can answer for (#519).
    pub needs_assignee: Option<bool>,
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
    urgency: Urgency,
    calculation: Option<serde_json::Value>,
    workflow_status: WorkflowStatus,
    /// Nobody answers for it, or a person who can no longer do the work (#519).
    needs_assignee: bool,
}

#[derive(Serialize)]
pub struct CaseOption {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub court_ref: Option<String>,
    /// The area of the case is criminal: the form starts with that count (#519).
    pub criminal: bool,
    /// The form asks where the case runs: its court has places with their own calendar, and none is known (#519).
    pub asks_place: bool,
    pub status: String,
}

#[derive(Serialize)]
pub struct MemberOption {
    pub id: i64,
    pub name: String,
}

async fn open_deadlines(
    user: &User,
    firm_id: i64,
    filters: &DeadlineFilters,
    waiting: &[Deadline],
) -> laravel::Result<Vec<Deadline>> {
    let mut query = Deadline::query().filter(Deadline::open_visible_to(user.id, firm_id));
    if let Some(assignee_id) = filters.assignee_id {
        query = query.filter(Deadline::assignee_id.eq(assignee_id));
    }
    if let Some(legal_case_id) = filters.legal_case_id {
        query = query.filter(Deadline::legal_case_id.eq(legal_case_id));
    }
    if let Some(status) = filters.workflow_status {
        query = query.filter(workflow_status_condition(status));
    }
    if filters.needs_assignee == Some(true) {
        let ids: Vec<i64> = waiting.iter().map(|deadline| deadline.id).collect();
        query = query.filter(Deadline::id.is_in(ids));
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
    urgency: Urgency,
    needs_assignee: bool,
) -> DeadlineRow {
    DeadlineRow {
        needs_assignee,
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
        urgency,
        calculation: deadline.calculation.map(shown_calculation),
    }
}

/// The list rows, each with its urgency against the court calendar of its court (loaded once per court).
async fn deadline_rows(
    firm_id: i64,
    deadlines: Vec<Deadline>,
    cases: &[CaseOption],
    members: &[MemberOption],
    today: civil::Date,
    waiting: &[Deadline],
) -> laravel::Result<Vec<DeadlineRow>> {
    let mut scale = UrgencyScale::new(firm_id, today);
    let mut rows = Vec::with_capacity(deadlines.len());
    for deadline in deadlines {
        let case = cases.iter().find(|c| c.id == deadline.legal_case_id);
        let urgency = scale.rate(&deadline).await?;
        let needs_assignee = waiting.iter().any(|w| w.id == deadline.id);
        rows.push(deadline_row(deadline, case, members, urgency, needs_assignee));
    }
    Ok(rows)
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<DeadlineFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::view_any, ctx.firm.id).await?;

    let waiting = stranded(ctx.firm.id, Deadline::open_visible_to(user.id, ctx.firm.id)).await?;
    let deadlines = open_deadlines(&user, ctx.firm.id, &filters, &waiting).await?;
    let cases = firm_cases(&user, ctx.firm.id).await?;
    let members = firm_members(ctx.firm.id).await?;
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    let rows = deadline_rows(ctx.firm.id, deadlines, &cases, &members, today, &waiting).await?;
    let reviews = review_rows(&user, ctx.firm.id, &cases).await?;
    let civil = civil_counts_in_criminal_cases(user.id, ctx.firm.id).await?;

    let can_manage = DeadlinePolicy::create(&user, ctx.firm.id).await;
    let publication_reviews = crate::http::handlers::law::publication_reviews::pending_rows(&user, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Deadlines/Index",
        props! {
            firm => ctx.firm,
            deadlines => rows,
            needs_assignee => waiting_rows(waiting, &cases),
            civil_in_criminal => recount_rows(civil, &cases),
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

/// The case a page opened "Novo prazo" from (#519).
#[laravel::query]
pub struct NewDeadlineQuery {
    pub processo: Option<i64>,
}

/// The form selects a case only when it was opened from that case. It never presumes one: a deadline in the wrong case
/// is counted on the wrong calendar and nobody misses it.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<NewDeadlineQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;
    if let Some(case_id) = query.processo {
        find_firm_case(&user, ctx.firm.id, case_id).await?;
    }

    let cases: Vec<CaseOption> = firm_cases(&user, ctx.firm.id)
        .await?
        .into_iter()
        .filter(|c| !CLOSED_CASE_STATUSES.contains(&c.status.as_str()))
        .collect();
    let selected_case_id = query.processo.filter(|id| cases.iter().any(|c| c.id == *id));
    let courts = court_options().await?;

    Ok(inertia::render(
        "Erp/Law/Deadlines/Create",
        props! {
            firm => ctx.firm,
            cases => cases,
            selected_case_id => selected_case_id,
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

    let mut legal_case = find_firm_case(&user, ctx.firm.id, input.legal_case_id).await?;
    let place = answered_place(&legal_case, input.case_place.as_deref()).await?;
    let request = deadline_request(&input, &legal_case).await?;
    recess_answered(ctx.firm.id, &request).await?;

    let new = NewDeadline {
        title: input.title,
        assignee_id: input.assignee_id,
        request,
    };
    create_assigned(&legal_case, &user, new, input.add_to_team).await?;
    if let Some(place) = place {
        remember_place(&mut legal_case, &place, user.id).await?;
    }

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Prazo cadastrado com sucesso."))
}

/// The firm's case with this id if the user may see it (sealed cases, #28), or 404 so it is never revealed.
pub async fn find_firm_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    LegalCase::find_visible(user.id, firm_id, case_id).await
}

/// The firm's cases this user may see (sealed cases only for their allow-list, #28), by title.
pub async fn firm_cases(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?;

    let directory = CourtDirectory::load().await?;
    let mut options: Vec<CaseOption> = cases
        .into_iter()
        .map(|c| {
            let text = c.text();
            let place = directory.place_of(&c);
            CaseOption {
                court_ref: place.court.code(),
                asks_place: place.asks_place,
                id: c.id,
                criminal: c.is_criminal(),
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

/// How many waiting deadlines the notice names; the others are one link away.
const WAITING_NAMED: usize = 5;

/// The deadlines that need a responsible person, whatever the filters of the list (#519).
#[derive(Serialize)]
struct Waiting {
    total: usize,
    nearest: Vec<WaitingRow>,
}

#[derive(Serialize)]
struct WaitingRow {
    id: i64,
    title: String,
    case_label: String,
    fatal_deadline: civil::Date,
}

fn waiting_rows(waiting: Vec<Deadline>, cases: &[CaseOption]) -> Waiting {
    let label = |id: i64| cases.iter().find(|c| c.id == id).map(case_label).unwrap_or_default();
    let total = waiting.len();
    let nearest = waiting
        .into_iter()
        .take(WAITING_NAMED)
        .map(|deadline| WaitingRow {
            id: deadline.id,
            case_label: label(deadline.legal_case_id),
            title: deadline.title,
            fatal_deadline: deadline.fatal_deadline,
        })
        .collect();
    Waiting { total, nearest }
}

/// An open deadline of a criminal case that was counted as civil, with the date of the criminal count (#519).
#[derive(Serialize)]
struct RecountRow {
    id: i64,
    title: String,
    case_label: String,
    fatal_deadline: civil::Date,
    criminal_fatal_date: Option<civil::Date>,
}

fn recount_rows(found: Vec<Recount>, cases: &[CaseOption]) -> Vec<RecountRow> {
    let label = |id: i64| cases.iter().find(|c| c.id == id).map(case_label).unwrap_or_default();
    found
        .into_iter()
        .map(|row| RecountRow {
            id: row.deadline.id,
            case_label: label(row.deadline.legal_case_id),
            title: row.deadline.title,
            fatal_deadline: row.deadline.fatal_deadline,
            criminal_fatal_date: row.criminal_fatal_date,
        })
        .collect()
}

fn case_label(case: &CaseOption) -> String {
    case.case_number.clone().unwrap_or_else(|| case.title.clone())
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
    calculation: serde_json::Value,
    /// Filed: the review waits for the double check (#519).
    awaits_check: bool,
}

/// The pending proposals of the cases the user may see, and only those (#399).
async fn review_rows(user: &User, firm_id: i64, cases: &[CaseOption]) -> laravel::Result<Vec<ReviewRow>> {
    let reviews = DeadlineReview::pending_visible(user.id, firm_id).await?;
    let deadline_ids: Vec<i64> = reviews.iter().map(|review| review.deadline_id).collect();
    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::id.is_in(deadline_ids))
        .get()
        .await?;

    let mut rows = Vec::with_capacity(reviews.len());
    for review in reviews {
        let Some(deadline) = deadlines.iter().find(|d| d.id == review.deadline_id) else {
            continue;
        };
        let case = cases.iter().find(|c| c.id == deadline.legal_case_id);
        rows.push(ReviewRow {
            id: review.id,
            deadline_id: deadline.id,
            deadline_title: deadline.title.clone(),
            case_label: case.map(case_label).unwrap_or_default(),
            previous_fatal_deadline: review.previous_fatal_deadline,
            proposed_fatal_deadline: review.proposed_fatal_deadline,
            previous_soft_deadline: review.previous_soft_deadline,
            proposed_soft_deadline: review.proposed_soft_deadline,
            calculation: shown_calculation(review.proposed_calculation),
            reason: shown_citation(&review.reason),
            awaits_check: deadline.awaits_double_check(),
        });
    }
    Ok(rows)
}
