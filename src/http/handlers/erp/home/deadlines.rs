//! "Próximos prazos": the nearest open deadlines, in the order and with the urgency of the Prazos page.

use laravel::time::civil;
use serde::Serialize;

use super::{Viewer, case_label};
use crate::http::handlers::deadlines::{Urgency, UrgencyScale};
use crate::models::{Deadline, LegalCase};
use crate::services::deadline_assignees::{needs_new_assignee, stranded};
use crate::services::stagnation::days_between;

const LISTED: u64 = 6;

#[derive(Serialize)]
pub struct DeadlineEntry {
    id: i64,
    title: String,
    case: Option<CaseRef>,
    fatal_date: civil::Date,
    internal_date: civil::Date,
    /// Calendar days to the fatal date: 0 today, negative once it has passed.
    days_left: i64,
    state: State,
    /// Nobody answers for it, or a person who can no longer do the work (#519).
    needs_assignee: bool,
    href: String,
}

#[derive(Serialize)]
struct CaseRef {
    id: i64,
    label: String,
    is_sealed: bool,
}

/// The urgency of the Prazos page in the words of the board.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// "Vencido": the fatal date has passed.
    Overdue,
    /// "Vence hoje": the fatal date is today.
    Fatal,
    /// "Próximos 5 dias úteis", on the calendar of the court.
    Warning,
    /// "No prazo".
    Ok,
}

impl From<Urgency> for State {
    fn from(urgency: Urgency) -> Self {
        match urgency {
            Urgency::Overdue => Self::Overdue,
            Urgency::Today => Self::Fatal,
            Urgency::Upcoming => Self::Warning,
            Urgency::Later => Self::Ok,
        }
    }
}

pub async fn nearest(viewer: &Viewer<'_>) -> laravel::Result<Option<Vec<DeadlineEntry>>> {
    if !viewer.sees_deadlines {
        return Ok(None);
    }
    let deadlines = Deadline::query()
        .filter(Deadline::open_visible_to(viewer.user.id, viewer.firm_id))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(LISTED)
        .get()
        .await?;
    let cases = viewer
        .visible_cases(deadlines.iter().map(|deadline| deadline.legal_case_id).collect())
        .await?;

    let mut scale = UrgencyScale::new(viewer.firm_id, viewer.today);
    let mut entries = Vec::with_capacity(deadlines.len());
    for deadline in deadlines {
        let state = scale.rate(&deadline).await?.into();
        let case = cases.get(&deadline.legal_case_id).map(case_ref);
        let needs_assignee = needs_new_assignee(&deadline).await?;
        entries.push(DeadlineEntry {
            needs_assignee,
            ..entry(deadline, case, state, viewer.today)
        });
    }
    Ok(Some(entries))
}

/// How many of all the open deadlines need a responsible person, not only of the listed ones (#519): the number of the
/// notice on the Prazos page.
pub async fn waiting(viewer: &Viewer<'_>) -> laravel::Result<Option<usize>> {
    if !viewer.sees_deadlines {
        return Ok(None);
    }
    let visible = Deadline::open_visible_to(viewer.user.id, viewer.firm_id);
    Ok(Some(stranded(viewer.firm_id, visible).await?.len()))
}

fn entry(deadline: Deadline, case: Option<CaseRef>, state: State, today: civil::Date) -> DeadlineEntry {
    DeadlineEntry {
        href: format!("/erp/juridico/prazos/{}", deadline.id),
        id: deadline.id,
        title: deadline.title,
        case,
        fatal_date: deadline.fatal_deadline,
        internal_date: deadline.soft_deadline,
        days_left: days_between(today, deadline.fatal_deadline),
        state,
        needs_assignee: false,
    }
}

fn case_ref(case: &LegalCase) -> CaseRef {
    CaseRef {
        id: case.id,
        label: case_label(case),
        is_sealed: case.is_sealed,
    }
}
