//! The merged agenda: one typed union of everything that has a date on the shared calendar.
//!
//! To add a kind (e.g. hearings, #30): add a variant to [`AgendaItem`], a `collect_*` function
//! that applies [`AgendaScope`] (including `scope.visible_case_ids()` for sealed cases, #28), call it from [`collect`], and render the new `kind` in
//! `resources/js/pages/Erp/Agenda/Index.tsx`. See `docs/domain/agenda.md`.

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use super::{AgendaScope, TIMEZONE, local_day_start};
use crate::models::hearing::hearing_type_label;
use crate::models::{Appointment, Deadline, ExpertExamination, Hearing, PublicationReview, Task};

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgendaItem {
    Appointment(AppointmentItem),
    Task(TaskDueItem),
    Deadline(DeadlineItem),
    Hearing(HearingItem),
    ExpertExamination(ExpertExaminationItem),
}

#[derive(Serialize)]
pub struct AppointmentItem {
    pub id: i64,
    pub title: String,
    pub area: String,
    /// First local (São Paulo) day of the appointment.
    pub date: civil::Date,
    /// Last local day; equal to `date` unless the appointment spans midnight.
    pub end_date: civil::Date,
    pub start_time: String,
    pub end_time: String,
    /// Local `YYYY-MM-DDTHH:MM`, ready for a `datetime-local` input.
    pub starts_local: String,
    pub ends_local: String,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    pub all_day: bool,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub legal_case_id: Option<i64>,
    pub case_title: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

#[derive(Serialize)]
pub struct TaskDueItem {
    pub id: i64,
    pub title: String,
    pub area: String,
    pub date: civil::Date,
    pub status: String,
    pub priority: String,
    pub legal_case_id: Option<i64>,
    pub case_title: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

/// A read-only date of a `Deadline`: either its internal target (`soft`) or its fatal date.
#[derive(Serialize)]
pub struct DeadlineItem {
    pub id: i64,
    pub title: String,
    pub area: &'static str,
    pub date: civil::Date,
    /// `soft` (prazo interno) or `fatal` (prazo fatal).
    pub deadline_date: &'static str,
    pub deadline_kind: String,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
    /// Pending review: the source publication was cancelled or changed and a lawyer has not decided yet (#91).
    pub publication_review_id: Option<i64>,
}

impl AgendaItem {
    pub fn legal_case_id(&self) -> Option<i64> {
        match self {
            AgendaItem::Appointment(item) => item.legal_case_id,
            AgendaItem::Task(item) => item.legal_case_id,
            AgendaItem::Deadline(item) => Some(item.legal_case_id),
            AgendaItem::Hearing(item) => Some(item.legal_case_id),
            AgendaItem::ExpertExamination(item) => Some(item.legal_case_id),
        }
    }

    fn sort_key(&self) -> (civil::Date, u8, String) {
        match self {
            AgendaItem::Deadline(item) => (item.date, 0, String::new()),
            AgendaItem::Task(item) => (item.date, 1, String::new()),
            AgendaItem::Appointment(item) if item.all_day => (item.date, 2, String::new()),
            AgendaItem::Appointment(item) => (item.date, 3, item.start_time.clone()),
            AgendaItem::Hearing(item) => (item.date, 3, item.start_time.clone()),
            AgendaItem::ExpertExamination(item) => match &item.time {
                Some(time) => (item.date, 3, time.clone()),
                None => (item.date, 0, String::new()),
            },
        }
    }
}

/// Every item between `start` and `end` (inclusive, local days) that the scope allows, sorted by date.
pub async fn collect(scope: &AgendaScope, start: civil::Date, end: civil::Date) -> laravel::Result<Vec<AgendaItem>> {
    let mut items = Vec::new();
    items.extend(collect_appointments(scope, start, end).await?);
    items.extend(collect_task_due_dates(scope, start, end).await?);
    items.extend(collect_deadline_dates(scope, start, end).await?);
    items.extend(collect_hearings(scope, start, end).await?);
    items.extend(collect_expert_examination_dates(scope, start, end).await?);

    sort(&mut items);

    Ok(items)
}

/// By day: deadlines, tasks, all-day items, then by time.
pub fn sort(items: &mut [AgendaItem]) {
    items.sort_by_key(AgendaItem::sort_key);
}

async fn collect_appointments(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    let range_start = local_day_start(start)?;
    let range_end = local_day_start(end.tomorrow()?)?;

    let appointments = Appointment::query()
        .filter(Appointment::firm_id.eq(scope.firm_id))
        .filter(Appointment::starts_at.lt(range_end) & Appointment::ends_at.ge(range_start))
        .filter(scope.area.as_deref().map(|area| Appointment::area.eq(area)))
        .filter(scope.assignee_id.map(|id| Appointment::responsible_user_id.eq(id)))
        .filter(scope.legal_case_id.map(|id| Appointment::legal_case_id.eq(id)))
        .filter(if scope.can_view_cases {
            Appointment::legal_case_id.is_null() | Appointment::legal_case_id.is_in(scope.visible_case_ids())
        } else {
            Appointment::legal_case_id.is_null()
        })
        .order_by(Appointment::starts_at.asc())
        .get()
        .await?;

    let mut items = Vec::with_capacity(appointments.len());
    for appointment in appointments {
        items.push(appointment_item(scope, appointment)?);
    }

    Ok(items)
}

/// One appointment as an agenda item, with its times in the firm's local time.
fn appointment_item(scope: &AgendaScope, appointment: Appointment) -> laravel::Result<AgendaItem> {
    let starts = appointment.starts_at.in_tz(TIMEZONE)?;
    let ends = appointment.ends_at.in_tz(TIMEZONE)?;
    Ok(AgendaItem::Appointment(AppointmentItem {
        date: starts.date(),
        end_date: ends.date(),
        start_time: starts.strftime("%H:%M").to_string(),
        end_time: ends.strftime("%H:%M").to_string(),
        starts_local: starts.strftime("%Y-%m-%dT%H:%M").to_string(),
        ends_local: ends.strftime("%Y-%m-%dT%H:%M").to_string(),
        case_title: scope.case_title(appointment.legal_case_id),
        responsible_name: scope.member_name(appointment.responsible_user_id),
        id: appointment.id,
        title: appointment.title,
        area: appointment.area,
        starts_at: appointment.starts_at,
        ends_at: appointment.ends_at,
        all_day: appointment.all_day,
        location: appointment.location,
        notes: appointment.notes,
        legal_case_id: appointment.legal_case_id,
        responsible_user_id: appointment.responsible_user_id,
    }))
}

async fn collect_task_due_dates(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    let tasks = Task::query()
        .filter(Task::firm_id.eq(scope.firm_id))
        .filter(Task::due_on.ge(start) & Task::due_on.le(end))
        .filter(scope.area.as_deref().map(|area| Task::area.eq(area)))
        .filter(scope.assignee_id.map(|id| Task::assignee_id.eq(id)))
        .filter(scope.legal_case_id.map(|id| Task::legal_case_id.eq(id)))
        .filter(if scope.can_view_cases {
            Task::legal_case_id.is_null() | Task::legal_case_id.is_in(scope.visible_case_ids())
        } else {
            Task::legal_case_id.is_null()
        })
        .order_by(Task::id.asc())
        .get()
        .await?;

    Ok(tasks
        .into_iter()
        .filter_map(|task| {
            let date = task.due_on?;
            Some(AgendaItem::Task(TaskDueItem {
                case_title: scope.case_title(task.legal_case_id),
                responsible_name: scope.member_name(task.assignee_id),
                id: task.id,
                title: task.title,
                area: task.area,
                date,
                status: task.status,
                priority: task.priority,
                legal_case_id: task.legal_case_id,
                responsible_user_id: task.assignee_id,
            }))
        })
        .collect())
}

/// Deadlines belong to cases, so they show only in the Jurídico area and only to users who may view cases.
/// Dates are read as stored; the deadline engine (#24) owns how they are computed.
async fn collect_deadline_dates(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    if !scope.can_view_cases || scope.area.as_deref().is_some_and(|area| area != "law") {
        return Ok(Vec::new());
    }

    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(scope.firm_id))
        .filter(Deadline::completed_at.is_null() & Deadline::cancelled_at.is_null())
        .filter(Deadline::legal_case_id.is_in(scope.visible_case_ids()))
        .filter(
            (Deadline::soft_deadline.ge(start) & Deadline::soft_deadline.le(end))
                | (Deadline::fatal_deadline.ge(start) & Deadline::fatal_deadline.le(end)),
        )
        .filter(scope.assignee_id.map(|id| Deadline::assignee_id.eq(id)))
        .filter(scope.legal_case_id.map(|id| Deadline::legal_case_id.eq(id)))
        .order_by(Deadline::id.asc())
        .get()
        .await?;

    let under_review = PublicationReview::pending_by_deadline(scope.firm_id).await?;
    let mut items = Vec::new();
    for deadline in deadlines {
        let review_id = under_review.get(&deadline.id).copied();
        items.extend(deadline_items(scope, &deadline, start, end, review_id));
    }

    Ok(items)
}

/// The soft and fatal dates of a deadline that fall inside the window.
fn deadline_items(
    scope: &AgendaScope,
    deadline: &Deadline,
    start: civil::Date,
    end: civil::Date,
    publication_review_id: Option<i64>,
) -> Vec<AgendaItem> {
    let mut items = Vec::new();
    for (deadline_date, date) in [("soft", deadline.soft_deadline), ("fatal", deadline.fatal_deadline)] {
        if date < start || date > end {
            continue;
        }
        items.push(AgendaItem::Deadline(DeadlineItem {
            id: deadline.id,
            title: deadline.title.clone(),
            area: "law",
            date,
            deadline_date,
            deadline_kind: deadline.kind.clone(),
            legal_case_id: deadline.legal_case_id,
            case_title: scope.case_title(Some(deadline.legal_case_id)),
            responsible_user_id: deadline.assignee_id,
            responsible_name: scope.member_name(deadline.assignee_id),
            publication_review_id,
        }));
    }
    items
}

// --- Hearings and expert examinations (#30, `docs/domain/hearings.md`) ------------------------------------------

/// A hearing of a case. Cancelled hearings are left out.
#[derive(Serialize)]
pub struct HearingItem {
    pub id: i64,
    /// pt-BR label of the hearing type.
    pub title: String,
    pub area: &'static str,
    pub date: civil::Date,
    pub start_time: String,
    pub end_time: Option<String>,
    /// The instants behind the times above, for Início (#392); the agenda page does not receive them.
    #[serde(skip)]
    pub starts_at: Timestamp,
    #[serde(skip)]
    pub ends_at: Option<Timestamp>,
    pub hearing_type: String,
    pub mode: String,
    pub status: String,
    pub location: Option<String>,
    pub link: Option<String>,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

/// A dated event of an open expert examination: the examination itself or the report due date set by the court.
#[derive(Serialize)]
pub struct ExpertExaminationItem {
    pub id: i64,
    pub title: String,
    pub area: &'static str,
    pub date: civil::Date,
    /// `examination` (data da perícia) or `report_due` (prazo do laudo).
    pub examination_event: &'static str,
    pub time: Option<String>,
    /// The instant behind `time`, for Início (#392); the agenda page does not receive it.
    #[serde(skip)]
    pub starts_at: Option<Timestamp>,
    pub place: Option<String>,
    pub status: String,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

/// Hearings and expert examinations belong to cases: Jurídico area only, users with `law.cases.view` only, and only
/// cases listed in the scope's case titles (the agenda's visible cases).
fn allows_case_events(scope: &AgendaScope) -> bool {
    scope.can_view_cases && scope.area.as_deref().is_none_or(|area| area == "law")
}

/// `case_titles` holds only the cases visible to the user (sealed-case allow-list, #28); the queries below also
/// filter with `scope.visible_case_ids()`.
fn is_visible_case(scope: &AgendaScope, legal_case_id: i64) -> bool {
    scope.case_titles.contains_key(&legal_case_id)
}

async fn collect_hearings(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    if !allows_case_events(scope) {
        return Ok(Vec::new());
    }

    let hearings = Hearing::query()
        .filter(Hearing::firm_id.eq(scope.firm_id))
        .filter(
            Hearing::starts_at.ge(local_day_start(start)?) & Hearing::starts_at.lt(local_day_start(end.tomorrow()?)?),
        )
        .filter(Hearing::status.ne("cancelled"))
        .filter(scope.assignee_id.map(|id| Hearing::responsible_user_id.eq(id)))
        .filter(scope.legal_case_id.map(|id| Hearing::legal_case_id.eq(id)))
        .filter(Hearing::legal_case_id.is_in(scope.visible_case_ids()))
        .order_by(Hearing::starts_at.asc())
        .get()
        .await?;

    let mut items = Vec::with_capacity(hearings.len());
    for hearing in hearings.into_iter().filter(|h| is_visible_case(scope, h.legal_case_id)) {
        items.push(hearing_item(scope, hearing)?);
    }

    Ok(items)
}

/// One hearing as an agenda item, with its times in the firm's local time.
fn hearing_item(scope: &AgendaScope, hearing: Hearing) -> laravel::Result<AgendaItem> {
    let starts = hearing.starts_at.in_tz(TIMEZONE)?;
    let ends = hearing.ends_at.map(|t| t.in_tz(TIMEZONE)).transpose()?;
    Ok(AgendaItem::Hearing(HearingItem {
        title: hearing_type_label(&hearing.hearing_type).to_string(),
        area: "law",
        date: starts.date(),
        start_time: starts.strftime("%H:%M").to_string(),
        end_time: ends.map(|e| e.strftime("%H:%M").to_string()),
        starts_at: hearing.starts_at,
        ends_at: hearing.ends_at,
        case_title: scope.case_title(Some(hearing.legal_case_id)),
        responsible_name: scope.member_name(hearing.responsible_user_id),
        id: hearing.id,
        hearing_type: hearing.hearing_type,
        mode: hearing.mode,
        status: hearing.status,
        location: hearing.location,
        link: hearing.link,
        legal_case_id: hearing.legal_case_id,
        responsible_user_id: hearing.responsible_user_id,
    }))
}

/// Report due dates are shown as typed in (ordered by the court), never computed.
async fn collect_expert_examination_dates(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    if !allows_case_events(scope) {
        return Ok(Vec::new());
    }

    let range_start = local_day_start(start)?;
    let range_end = local_day_start(end.tomorrow()?)?;
    let examinations = ExpertExamination::query()
        .filter(ExpertExamination::firm_id.eq(scope.firm_id))
        .filter(ExpertExamination::status.ne("concluded"))
        .filter(
            (ExpertExamination::examination_at.ge(range_start) & ExpertExamination::examination_at.lt(range_end))
                | (ExpertExamination::report_due_on.ge(start) & ExpertExamination::report_due_on.le(end)),
        )
        .filter(
            scope
                .assignee_id
                .map(|id| ExpertExamination::responsible_user_id.eq(id)),
        )
        .filter(scope.legal_case_id.map(|id| ExpertExamination::legal_case_id.eq(id)))
        .filter(ExpertExamination::legal_case_id.is_in(scope.visible_case_ids()))
        .order_by(ExpertExamination::id.asc())
        .get()
        .await?;

    let window = (range_start, range_end);
    let mut items = Vec::new();
    for examination in examinations {
        if is_visible_case(scope, examination.legal_case_id) {
            items.extend(examination_items(scope, &examination, window, start, end)?);
        }
    }
    Ok(items)
}

/// The examination itself, when it falls inside the range, and its report, when it is due in the window.
fn examination_items(
    scope: &AgendaScope,
    examination: &ExpertExamination,
    (range_start, range_end): (Timestamp, Timestamp),
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    let mut items = Vec::new();
    if let Some(at) = examination.examination_at {
        let local = at.in_tz(TIMEZONE)?;
        if at >= range_start && at < range_end {
            let time = Some(local.strftime("%H:%M").to_string());
            items.push(examination_item(scope, examination, local.date(), "examination", time));
        }
    }
    if let Some(due) = examination.report_due_on
        && examination.status != "report_filed"
        && due >= start
        && due <= end
    {
        items.push(examination_item(scope, examination, due, "report_due", None));
    }
    Ok(items)
}

/// An expert examination as an agenda item; `examination_event` says which of its dates this is.
fn examination_item(
    scope: &AgendaScope,
    examination: &ExpertExamination,
    date: civil::Date,
    examination_event: &'static str,
    time: Option<String>,
) -> AgendaItem {
    AgendaItem::ExpertExamination(ExpertExaminationItem {
        id: examination.id,
        title: format!("Perícia — {}", examination.expert_name),
        area: "law",
        date,
        examination_event,
        starts_at: examination.examination_at.filter(|_| time.is_some()),
        time,
        place: examination.examination_place.clone(),
        status: examination.status.clone(),
        legal_case_id: examination.legal_case_id,
        case_title: scope.case_title(Some(examination.legal_case_id)),
        responsible_user_id: examination.responsible_user_id,
        responsible_name: scope.member_name(examination.responsible_user_id),
    })
}
