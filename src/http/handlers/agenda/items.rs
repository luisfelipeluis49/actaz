//! The merged agenda: one typed union of everything that has a date on the shared calendar.
//!
//! To add a kind (e.g. hearings, #30): add a variant to [`AgendaItem`], a `collect_*` function
//! that applies [`AgendaScope`] (including `scope.visible_case_ids()` for sealed cases, #28), call it from [`collect`], and render the new `kind` in
//! `resources/js/pages/Erp/Agenda/Index.tsx`. See `docs/domain/agenda.md`.

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use super::{AgendaScope, TIMEZONE, local_day_start};
use crate::models::{Appointment, Deadline, Task};

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgendaItem {
    Appointment(AppointmentItem),
    Task(TaskDueItem),
    Deadline(DeadlineItem),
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
}

impl AgendaItem {
    fn sort_key(&self) -> (civil::Date, u8, String) {
        match self {
            AgendaItem::Deadline(item) => (item.date, 0, String::new()),
            AgendaItem::Task(item) => (item.date, 1, String::new()),
            AgendaItem::Appointment(item) if item.all_day => (item.date, 2, String::new()),
            AgendaItem::Appointment(item) => (item.date, 3, item.start_time.clone()),
        }
    }
}

/// Every item between `start` and `end` (inclusive, local days) that the scope allows, sorted by date.
pub async fn collect(scope: &AgendaScope, start: civil::Date, end: civil::Date) -> laravel::Result<Vec<AgendaItem>> {
    let mut items = Vec::new();
    items.extend(collect_appointments(scope, start, end).await?);
    items.extend(collect_task_due_dates(scope, start, end).await?);
    items.extend(collect_deadline_dates(scope, start, end).await?);

    items.sort_by_key(AgendaItem::sort_key);

    Ok(items)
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
        let starts = appointment.starts_at.in_tz(TIMEZONE)?;
        let ends = appointment.ends_at.in_tz(TIMEZONE)?;

        items.push(AgendaItem::Appointment(AppointmentItem {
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
        }));
    }

    Ok(items)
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
        .filter(Deadline::completed_at.is_null())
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

    let mut items = Vec::new();
    for deadline in deadlines {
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
            }));
        }
    }

    Ok(items)
}
