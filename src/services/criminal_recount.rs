//! Open deadlines of criminal cases that were counted as civil (#519). Before rule `2026-12-25.3` there was no criminal
//! count, so their dates can be too late. Nothing is changed here: the page shows the criminal date next to the stored
//! one, and a person corrects each deadline (`deadline_changes::correct`), which keeps its history.

use laravel::time::civil::Date;

use crate::models::deadline::{calendar_for, kind_name, request_for};
use crate::models::deadline_workflow::WorkflowStatus;
use crate::models::{Deadline, LegalCase};
use crate::support::deadlines::{DeadlineKind, DoubledReason, LengthUnit, TriggerKind};
use crate::support::practice_areas::CRIMINAL_AREA;

pub struct Recount {
    pub deadline: Deadline,
    /// The date of the criminal count from the same facts, or `None` when they do not allow one.
    pub criminal_fatal_date: Option<Date>,
}

/// The open ones that this user may see, the nearest fatal date first. A date that came from a decision, a filed
/// deadline and one counted back from a hearing are left out: there is no criminal count to compare them with.
pub async fn civil_counts_in_criminal_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<Recount>> {
    let criminal_cases = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::practice_area.eq(CRIMINAL_AREA))
        .select_column(LegalCase::id);
    let deadlines = Deadline::query()
        .filter(Deadline::open_visible_to(user_id, firm_id) & Deadline::legal_case_id.is_in(criminal_cases))
        .filter(Deadline::kind.eq(kind_name(DeadlineKind::Procedural)) & Deadline::hand_basis.is_null())
        .filter(Deadline::workflow_status.is_null() | Deadline::workflow_status.ne(WorkflowStatus::Filed))
        .filter(Deadline::trigger_kind.is_null() | Deadline::trigger_kind.ne(TriggerKind::BackwardFromEvent))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?;
    let mut found = Vec::with_capacity(deadlines.len());
    for deadline in deadlines {
        found.push(Recount {
            criminal_fatal_date: criminal_date(&deadline).await?,
            deadline,
        });
    }
    Ok(found)
}

async fn criminal_date(deadline: &Deadline) -> laravel::Result<Option<Date>> {
    let Some(mut request) = request_for(deadline) else {
        return Ok(None);
    };
    request.kind = DeadlineKind::Criminal;
    request.unit = LengthUnit::Days;
    request.doubled_reason = request.doubled_reason.filter(|r| *r == DoubledReason::PublicDefender);
    let calendar = calendar_for(deadline.firm_id, &request).await?;
    Ok(calendar.calculate(&request).ok().map(|c| c.fatal_date))
}
