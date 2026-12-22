//! Shared Agenda & Tasks board used by CRM, Jurídico and ADM (`docs/domain/agenda.md`).

pub mod appointments;
pub mod court;
pub mod items;
pub mod task_statuses;
pub mod tasks;

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::task::{CASES_VIEW_PERMISSION, has_permission};
use crate::models::{FirmUser, LegalCase, Task, TaskPolicy, User};

/// Every agenda date and time is shown in the firm's local time; storage stays in UTC.
pub const TIMEZONE: &str = "America/Sao_Paulo";
/// Default length of the list view when no range is given.
const DEFAULT_LIST_DAYS: i64 = 30;
/// Longest range a single agenda request may cover.
const MAX_RANGE_DAYS: i64 = 366;
const MAX_BOARD_TASKS: u64 = 500;
/// Case statuses (#23) that are no longer offered when linking a task or appointment.
/// Existing links to such cases keep showing their title.
const CLOSED_CASE_STATUSES: [&str; 2] = ["closed", "archived"];

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/agenda", crm);
    route.get("/erp/juridico/agenda", law);
    route.get("/erp/adm/agenda", adm);

    route.post("/erp/agenda/tasks", tasks::store);
    route.put("/erp/agenda/tasks/{id}", tasks::update);
    route.delete("/erp/agenda/tasks/{id}", tasks::destroy);
    route.patch("/erp/agenda/tasks/{id}/status", task_statuses::update);

    route.post("/erp/agenda/appointments", appointments::store);
    route.put("/erp/agenda/appointments/{id}", appointments::update);
    route.delete("/erp/agenda/appointments/{id}", appointments::destroy);
}

#[laravel::query]
pub struct AgendaFilters {
    #[validate(one_of("all", "crm", "law", "adm"))]
    pub area: Option<String>,
    #[validate(one_of("board", "week", "list"))]
    pub view: Option<String>,
    /// `me` or a member's user ID.
    #[validate(max_length(20))]
    pub assignee: Option<String>,
    pub from: Option<civil::Date>,
    pub to: Option<civil::Date>,
    pub legal_case_id: Option<i64>,
    /// Any date inside the week to show in the week view.
    pub week: Option<civil::Date>,
}

#[derive(Serialize)]
struct AppliedFilters {
    area: String,
    view: String,
    assignee: Option<String>,
    from: Option<civil::Date>,
    to: Option<civil::Date>,
    legal_case_id: Option<i64>,
    week: Option<civil::Date>,
}

#[derive(Serialize)]
struct DateRange {
    start: civil::Date,
    end: civil::Date,
}

#[derive(Serialize)]
struct TaskCard {
    id: i64,
    title: String,
    description: Option<String>,
    area: String,
    status: String,
    priority: String,
    due_on: Option<civil::Date>,
    assignee_id: Option<i64>,
    assignee_name: Option<String>,
    legal_case_id: Option<i64>,
    case_title: Option<String>,
    completed_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct MemberOption {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    title: String,
    case_number: Option<String>,
    status: String,
}

#[derive(Serialize)]
struct AgendaPermissions {
    can_manage: bool,
    can_view_cases: bool,
}

/// What the current request may see; shared by the board and the merged agenda items.
pub struct AgendaScope {
    pub firm_id: i64,
    /// The viewer, for the sealed-case visibility helper (`LegalCase::visible_ids`, #28).
    pub user_id: i64,
    pub area: Option<String>,
    pub assignee_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub can_view_cases: bool,
    pub member_names: HashMap<i64, String>,
    pub case_titles: HashMap<i64, String>,
}

impl AgendaScope {
    fn member_name(&self, user_id: Option<i64>) -> Option<String> {
        user_id.and_then(|id| self.member_names.get(&id).cloned())
    }

    fn case_title(&self, legal_case_id: Option<i64>) -> Option<String> {
        legal_case_id.and_then(|id| self.case_titles.get(&id).cloned())
    }

    /// IDs of the cases this viewer may see (sealed cases only for their allow-list, #28).
    pub fn visible_case_ids(&self) -> laravel::db::Builder {
        LegalCase::visible_ids(self.user_id, self.firm_id)
    }
}

pub async fn crm(user: Authenticated<User>, Query(filters): Query<AgendaFilters>) -> laravel::Result<Page> {
    index(user, filters, "crm").await
}

pub async fn law(user: Authenticated<User>, Query(filters): Query<AgendaFilters>) -> laravel::Result<Page> {
    index(user, filters, "law").await
}

pub async fn adm(user: Authenticated<User>, Query(filters): Query<AgendaFilters>) -> laravel::Result<Page> {
    index(user, filters, "adm").await
}

async fn index(
    Authenticated(user): Authenticated<User>,
    filters: AgendaFilters,
    route_area: &'static str,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (can_manage, can_view_cases) = agenda_permissions(&user, ctx.firm.id).await?;
    let today = local_today()?;
    let area = filters.area.clone().unwrap_or_else(|| route_area.to_string());
    let view = filters.view.clone().unwrap_or_else(|| "board".to_string());
    let members = firm_members(ctx.firm.id).await?;
    let (cases, case_titles) = load_cases(user.id, ctx.firm.id, can_view_cases).await?;
    let scope = agenda_scope(&ctx, &user, &area, &filters, can_view_cases, &members, case_titles);
    let tasks = board_tasks(&scope, filters.from, filters.to).await?;
    let (start, end) = agenda_range(&view, &filters, today);
    let agenda_items = items::collect(&scope, start, end).await?;
    Ok(inertia::render(
        "Erp/Agenda/Index",
        props! {
            firm => ctx.firm,
            route_area => route_area,
            filters => applied_filters(filters, area, view, scope.legal_case_id),
            range => DateRange { start, end },
            today => today,
            tasks => tasks,
            items => agenda_items,
            members => members,
            cases => cases,
            current_user_id => user.id,
            permissions => AgendaPermissions { can_manage, can_view_cases },
        },
    )
    .without_ssr())
}

/// `(can_manage, can_view_cases)` for the viewer; the page itself requires `TaskPolicy::view_any`.
async fn agenda_permissions(user: &User, firm_id: i64) -> laravel::Result<(bool, bool)> {
    user.authorize(TaskPolicy::view_any, firm_id).await?;
    let can_manage = user.can(TaskPolicy::create, firm_id).await?;
    let can_view_cases = has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await;
    Ok((can_manage, can_view_cases))
}

/// Cases offered in the pickers (open ones only) and the titles of every case the viewer may see.
async fn load_cases(
    user_id: i64,
    firm_id: i64,
    can_view_cases: bool,
) -> laravel::Result<(Vec<CaseOption>, HashMap<i64, String>)> {
    let all_cases = if can_view_cases {
        firm_cases(user_id, firm_id).await?
    } else {
        Vec::new()
    };
    let case_titles: HashMap<i64, String> = all_cases.iter().map(|c| (c.id, c.title.clone())).collect();
    let cases: Vec<CaseOption> = all_cases
        .into_iter()
        .filter(|c| !CLOSED_CASE_STATUSES.contains(&c.status.as_str()))
        .collect();
    Ok((cases, case_titles))
}

/// `me` means the viewer; any other value must be a user ID to filter by.
fn assignee_filter(assignee: Option<&str>, user_id: i64) -> Option<i64> {
    match assignee {
        Some("me") => Some(user_id),
        Some(other) => other.parse::<i64>().ok(),
        None => None,
    }
}

/// What the current request may see; the board and the merged agenda items both use it.
fn agenda_scope(
    ctx: &FirmContext,
    user: &User,
    area: &str,
    filters: &AgendaFilters,
    can_view_cases: bool,
    members: &[MemberOption],
    case_titles: HashMap<i64, String>,
) -> AgendaScope {
    AgendaScope {
        firm_id: ctx.firm.id,
        user_id: user.id,
        area: (area != "all").then(|| area.to_owned()),
        assignee_id: assignee_filter(filters.assignee.as_deref(), user.id),
        legal_case_id: filters.legal_case_id.filter(|_| can_view_cases),
        can_view_cases,
        member_names: members.iter().map(|m| (m.id, m.name.clone())).collect(),
        case_titles,
    }
}

/// The window the items cover: the week around `filters.week` for the week view, else the list range.
fn agenda_range(view: &str, filters: &AgendaFilters, today: civil::Date) -> (civil::Date, civil::Date) {
    match view {
        "week" => week_of(filters.week.unwrap_or(today)),
        _ => list_range(filters.from, filters.to, today),
    }
}

fn applied_filters(filters: AgendaFilters, area: String, view: String, legal_case_id: Option<i64>) -> AppliedFilters {
    AppliedFilters {
        area,
        view,
        assignee: filters.assignee,
        from: filters.from,
        to: filters.to,
        legal_case_id,
        week: filters.week,
    }
}

async fn board_tasks(
    scope: &AgendaScope,
    from: Option<civil::Date>,
    to: Option<civil::Date>,
) -> laravel::Result<Vec<TaskCard>> {
    let tasks = Task::query()
        .filter(Task::firm_id.eq(scope.firm_id))
        .filter(scope.area.as_deref().map(|area| Task::area.eq(area)))
        .filter(scope.assignee_id.map(|id| Task::assignee_id.eq(id)))
        .filter(scope.legal_case_id.map(|id| Task::legal_case_id.eq(id)))
        .filter(if scope.can_view_cases {
            Task::legal_case_id.is_null() | Task::legal_case_id.is_in(scope.visible_case_ids())
        } else {
            Task::legal_case_id.is_null()
        })
        .filter(from.map(|date| Task::due_on.ge(date)))
        .filter(to.map(|date| Task::due_on.le(date)))
        .order_by(Task::due_on.asc())
        .order_by(Task::id.asc())
        .limit(MAX_BOARD_TASKS)
        .get()
        .await?;

    Ok(tasks.into_iter().map(|task| task_card(scope, task)).collect())
}

fn task_card(scope: &AgendaScope, task: Task) -> TaskCard {
    TaskCard {
        assignee_name: scope.member_name(task.assignee_id),
        case_title: scope.case_title(task.legal_case_id),
        id: task.id,
        title: task.title,
        description: task.description,
        area: task.area,
        status: task.status,
        priority: task.priority,
        due_on: task.due_on,
        assignee_id: task.assignee_id,
        legal_case_id: task.legal_case_id,
        completed_at: task.completed_at,
    }
}

async fn firm_members(firm_id: i64) -> laravel::Result<Vec<MemberOption>> {
    let user_ids: Vec<i64> = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();

    let users = User::query()
        .filter(User::id.is_in(&user_ids))
        .order_by(User::name.asc())
        .get()
        .await?;

    Ok(users
        .into_iter()
        .map(|u| MemberOption { id: u.id, name: u.name })
        .collect())
}

/// The firm's cases this user may see; sealed cases only for their allow-list (#28).
async fn firm_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id))
        .get()
        .await?;

    let mut options: Vec<CaseOption> = cases
        .into_iter()
        .map(|c| {
            let text = c.text();
            CaseOption {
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

pub fn local_today() -> laravel::Result<civil::Date> {
    Ok(laravel::now().in_tz(TIMEZONE)?.date())
}

/// Monday to Sunday of the week that contains `anchor`.
pub fn week_of(anchor: civil::Date) -> (civil::Date, civil::Date) {
    let offset = i64::from(anchor.weekday().to_monday_zero_offset());
    let start = anchor.saturating_sub(laravel::time::Span::new().days(offset));
    (start, start.saturating_add(laravel::time::Span::new().days(6)))
}

fn list_range(from: Option<civil::Date>, to: Option<civil::Date>, today: civil::Date) -> (civil::Date, civil::Date) {
    let start = from.unwrap_or(today);
    let longest = start.saturating_add(laravel::time::Span::new().days(MAX_RANGE_DAYS));
    let default_end = start.saturating_add(laravel::time::Span::new().days(DEFAULT_LIST_DAYS));
    let end = to.unwrap_or(default_end).max(start).min(longest);
    (start, end)
}

/// The first instant of `date` in São Paulo, as UTC.
pub fn local_day_start(date: civil::Date) -> laravel::Result<Timestamp> {
    Ok(date.at(0, 0, 0, 0).in_tz(TIMEZONE)?.timestamp())
}

/// Rejects an assignee who is not an active member of the firm.
pub async fn ensure_member(firm_id: i64, user_id: Option<i64>, field: &str) -> laravel::Result<()> {
    let Some(user_id) = user_id else {
        return Ok(());
    };
    if FirmUser::active_in_firm(user_id, firm_id).await?.is_none() {
        return Err(field_error(field, "Selecione um membro ativo do escritório."));
    }
    Ok(())
}

/// Rejects a case from another firm, a sealed case the user is not authorised for (#28), or any case when the
/// user may not view cases (`law.cases.view`). All get the same message, so it can't probe for sealed cases.
pub async fn ensure_linkable_case(user: &User, firm_id: i64, legal_case_id: Option<i64>) -> laravel::Result<()> {
    if legal_case_id.is_none() {
        return Ok(());
    }
    let visible = LegalCase::can_view_id(user.id, firm_id, legal_case_id).await?;
    if !visible || !has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await {
        return Err(field_error("legal_case_id", "Selecione um processo do escritório."));
    }
    Ok(())
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
