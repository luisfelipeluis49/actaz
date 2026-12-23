//! "Agenda de hoje", or of the week or month from today: the merged agenda (`agenda::items`) for one person.
//!
//! The board has one line per item, so what the agenda page shows with badges goes into the title here: which date of
//! a deadline it is, that a laudo is due, and that a hearing was postponed.

use std::collections::{HashMap, HashSet};

use laravel::time::{Dates, Timestamp, ToSpan, civil};
use serde::Serialize;

use super::Viewer;
use crate::models::task::{CASES_VIEW_PERMISSION, has_permission};
use crate::models::{LegalCase, TaskPolicy};
use crate::services::agenda::AgendaScope;
use crate::services::agenda::items::{
    self, AgendaItem, AppointmentItem, DeadlineItem, ExpertExaminationItem, HearingItem, TaskDueItem,
};
use crate::support::local_time::{TIMEZONE, local_day_start};

/// How far ahead the block looks, today included.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    Hoje,
    Semana,
    Mes,
}

impl Span {
    pub fn from_query(value: Option<&str>) -> Self {
        match value {
            Some("semana") => Self::Semana,
            Some("mes") => Self::Mes,
            _ => Self::Hoje,
        }
    }

    pub fn last_day(self, today: civil::Date) -> civil::Date {
        match self {
            Self::Hoje => today,
            Self::Semana => today.plus(6.days()),
            Self::Mes => today.plus(29.days()),
        }
    }
}

#[derive(Serialize)]
pub struct AgendaEntry {
    id: i64,
    /// `appointment`, `task`, `fatal_deadline`, `internal_deadline`, `hearing` or `examination`.
    kind: &'static str,
    title: String,
    /// The day it is listed under: today for an appointment that began before today.
    date: civil::Date,
    /// São Paulo time with its offset (`2026-12-21T09:30:00-03:00`); `None` when the item has no time of day.
    /// Before `date` when the appointment began on an earlier day.
    starts_at: Option<String>,
    ends_at: Option<String>,
    location: Option<String>,
    case_label: Option<String>,
    /// A finished task, a hearing held, an examination whose report was filed, or an appointment that has ended.
    done: bool,
    href: String,
}

/// The user's own agenda, in the order of the agenda page: by day, untimed items first, then by time.
pub async fn own_items(viewer: &Viewer<'_>, span: Span) -> laravel::Result<Option<Vec<AgendaEntry>>> {
    if !TaskPolicy::view_any(viewer.user, viewer.firm_id).await {
        return Ok(None);
    }
    let scope = own_scope(viewer).await?;
    let mut items = items::collect(&scope, viewer.today, span.last_day(viewer.today)).await?;
    drop_finished_at_midnight(&mut items, local_day_start(viewer.today)?);
    drop_internal_dates_that_are_fatal(&mut items);
    list_under_today(&mut items, viewer.today);

    let cases = viewer
        .visible_cases(items.iter().filter_map(AgendaItem::legal_case_id).collect())
        .await?;
    items
        .into_iter()
        .map(|item| entry(item, &cases, viewer.now))
        .collect::<laravel::Result<Vec<_>>>()
        .map(Some)
}

/// An appointment that began before today is under way when the day starts: it comes before the first one of the day.
fn list_under_today(items: &mut [AgendaItem], today: civil::Date) {
    for item in items.iter_mut() {
        if let AgendaItem::Appointment(item) = item
            && item.date < today
        {
            item.date = today;
            item.start_time = "00:00".to_owned();
        }
    }
    items::sort(items);
}

/// The agenda page's scope with "minha agenda" on, for every area. Titles are read later, only for the cases that
/// have something in the period, so the map holds the visible cases without their titles.
async fn own_scope(viewer: &Viewer<'_>) -> laravel::Result<AgendaScope> {
    let can_view_cases = has_permission(viewer.user.id, viewer.firm_id, CASES_VIEW_PERMISSION).await;
    let visible_ids = match can_view_cases {
        true => {
            let visible = LegalCase::visible_to(viewer.user.id, viewer.firm_id);
            LegalCase::query().filter(visible).pluck(LegalCase::id).await?
        }
        false => Vec::new(),
    };
    Ok(AgendaScope {
        firm_id: viewer.firm_id,
        user_id: viewer.user.id,
        area: None,
        assignee_id: Some(viewer.user.id),
        legal_case_id: None,
        can_view_cases,
        member_names: HashMap::new(),
        case_titles: visible_ids.into_iter().map(|id| (id, String::new())).collect(),
    })
}

/// An appointment that ended at 00:00 today belongs to yesterday.
fn drop_finished_at_midnight(items: &mut Vec<AgendaItem>, day_start: Timestamp) {
    items.retain(|item| !matches!(item, AgendaItem::Appointment(item) if item.ends_at <= day_start));
}

/// A deadline whose internal and fatal dates are the same day appears once, as fatal.
fn drop_internal_dates_that_are_fatal(items: &mut Vec<AgendaItem>) {
    let fatal: HashSet<(i64, civil::Date)> = items
        .iter()
        .filter_map(|item| match item {
            AgendaItem::Deadline(item) if item.deadline_date == "fatal" => Some((item.id, item.date)),
            _ => None,
        })
        .collect();
    items.retain(|item| match item {
        AgendaItem::Deadline(item) => item.deadline_date != "soft" || !fatal.contains(&(item.id, item.date)),
        _ => true,
    });
}

fn entry(item: AgendaItem, cases: &HashMap<i64, LegalCase>, now: Timestamp) -> laravel::Result<AgendaEntry> {
    let case = item.legal_case_id().and_then(|id| cases.get(&id));
    let entry = match item {
        AgendaItem::Appointment(item) => appointment(item, now)?,
        AgendaItem::Task(item) => task(item),
        AgendaItem::Deadline(item) => deadline(item),
        AgendaItem::Hearing(item) => hearing(item)?,
        AgendaItem::ExpertExamination(item) => examination(item)?,
    };
    Ok(AgendaEntry {
        case_label: case.map(|case| case.text().title),
        ..entry
    })
}

fn appointment(item: AppointmentItem, now: Timestamp) -> laravel::Result<AgendaEntry> {
    let timed = !item.all_day;
    Ok(AgendaEntry {
        id: item.id,
        kind: "appointment",
        title: item.title,
        starts_at: timed.then(|| local(item.starts_at)).transpose()?,
        ends_at: timed.then(|| local(item.ends_at)).transpose()?,
        location: item.location,
        case_label: None,
        done: item.ends_at <= now,
        href: format!("{}?view=week&week={}", agenda_path(&item.area), item.date),
        date: item.date,
    })
}

fn task(item: TaskDueItem) -> AgendaEntry {
    AgendaEntry {
        id: item.id,
        kind: "task",
        title: item.title,
        date: item.date,
        starts_at: None,
        ends_at: None,
        location: None,
        case_label: None,
        done: item.status == "done",
        href: agenda_path(&item.area).to_owned(),
    }
}

fn deadline(item: DeadlineItem) -> AgendaEntry {
    let (kind, date_label) = match item.deadline_date {
        "fatal" => ("fatal_deadline", "Prazo fatal"),
        _ => ("internal_deadline", "Prazo interno"),
    };
    AgendaEntry {
        id: item.id,
        kind,
        title: format!("{date_label}: {}", item.title),
        date: item.date,
        starts_at: None,
        ends_at: None,
        location: None,
        case_label: None,
        done: false,
        href: format!("/erp/juridico/prazos/{}", item.id),
    }
}

fn hearing(item: HearingItem) -> laravel::Result<AgendaEntry> {
    let online = (item.mode == "virtual").then(|| "Videoconferência".to_owned());
    Ok(AgendaEntry {
        id: item.id,
        kind: "hearing",
        date: item.date,
        title: match item.status.as_str() {
            "postponed" => format!("{} (adiada)", item.title),
            _ => item.title,
        },
        starts_at: Some(local(item.starts_at)?),
        ends_at: item.ends_at.map(local).transpose()?,
        location: item.location.or(online),
        case_label: None,
        done: item.status == "held",
        href: case_path(item.legal_case_id),
    })
}

fn examination(item: ExpertExaminationItem) -> laravel::Result<AgendaEntry> {
    Ok(AgendaEntry {
        id: item.id,
        kind: "examination",
        date: item.date,
        title: match item.examination_event {
            "report_due" => format!("Prazo do laudo pericial: {}", item.title),
            _ => item.title,
        },
        starts_at: item.starts_at.map(local).transpose()?,
        ends_at: None,
        location: item.place,
        case_label: None,
        done: item.status == "report_filed",
        href: case_path(item.legal_case_id),
    })
}

/// Reads the same whether the page parses it or slices the time out of it.
fn local(at: Timestamp) -> laravel::Result<String> {
    Ok(at.in_tz(TIMEZONE)?.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

fn agenda_path(area: &str) -> &'static str {
    match area {
        "crm" => "/erp/crm/agenda",
        "adm" => "/erp/adm/agenda",
        _ => "/erp/juridico/agenda",
    }
}

fn case_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}")
}
