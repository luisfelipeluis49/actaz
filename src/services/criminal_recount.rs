//! Open deadlines of criminal cases that were counted as civil (#519). Before rule `2026-12-25.3` there was no criminal
//! count, so their dates can be too late. Nothing is changed here: the page lists them, and a person corrects each
//! deadline (`deadline_changes::correct`), which keeps its history.

use std::collections::HashSet;

use laravel::db::Condition;

use crate::models::deadline::kind_name;
use crate::models::deadline_workflow::WorkflowStatus;
use crate::models::{Deadline, LegalCase};
use crate::support::deadlines::{CourtRef, DeadlineKind, TriggerKind};
use crate::support::practice_areas::CRIMINAL_AREA;

/// Open deadlines of the user counted forward by the CPC. A date that came from a decision, a filed deadline and one
/// counted back from a hearing are left out: there is no criminal count to compare them with.
fn civil_counts(user_id: i64, firm_id: i64) -> Condition {
    Deadline::open_visible_to(user_id, firm_id)
        & Deadline::kind.eq(kind_name(DeadlineKind::Procedural))
        & Deadline::hand_basis.is_null()
        & (Deadline::workflow_status.is_null() | Deadline::workflow_status.ne(WorkflowStatus::Filed))
        & (Deadline::trigger_kind.is_null() | Deadline::trigger_kind.ne(TriggerKind::BackwardFromEvent))
}

fn civil_counts_in_criminal(user_id: i64, firm_id: i64) -> Condition {
    let criminal_cases = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::practice_area.eq(CRIMINAL_AREA))
        .select_column(LegalCase::id);
    civil_counts(user_id, firm_id) & Deadline::legal_case_id.is_in(criminal_cases)
}

/// The nearest fatal date first. There is no criminal date to show: the same act may have another length there, as an
/// appeal, with 15 business days in the CPC and 5 days in the CPP (art. 593).
pub async fn civil_counts_in_criminal_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<Deadline>> {
    nearest_first(civil_counts_in_criminal(user_id, firm_id)).await
}

/// Which of these deadlines are on that list, for the assistant: it warns by the same rule as the page.
pub async fn among_civil_counts_in_criminal_cases(
    user_id: i64,
    firm_id: i64,
    deadline_ids: Vec<i64>,
) -> laravel::Result<HashSet<i64>> {
    let ids = Deadline::query()
        .filter(civil_counts_in_criminal(user_id, firm_id) & Deadline::id.is_in(deadline_ids))
        .pluck(Deadline::id)
        .await?;
    Ok(ids.into_iter().collect())
}

/// Civil counts in cases without a practice area, which may be criminal ones: nobody was warned about them. The labour
/// courts have no criminal cases.
pub async fn civil_counts_without_area(user_id: i64, firm_id: i64) -> laravel::Result<Vec<Deadline>> {
    let unknown_area = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::practice_area.is_null())
        .select_column(LegalCase::id);
    let mut deadlines =
        nearest_first(civil_counts(user_id, firm_id) & Deadline::legal_case_id.is_in(unknown_area)).await?;
    deadlines.retain(|deadline| {
        let court = deadline.court_ref.as_deref().and_then(CourtRef::parse);
        !court.is_some_and(|court| court.is_labour_justice())
    });
    Ok(deadlines)
}

async fn nearest_first(condition: Condition) -> laravel::Result<Vec<Deadline>> {
    Deadline::query()
        .filter(condition)
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await
}
