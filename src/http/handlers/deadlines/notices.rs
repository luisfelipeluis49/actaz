//! What the Prazos page says above its list (#519): deadlines without a responsible person, civil counts in criminal cases
//! and civil counts in cases whose area nobody filled in.

use laravel::time::civil;
use serde::Serialize;

use super::CaseOption;
use crate::models::Deadline;
use crate::services::criminal_recount::Recount;

/// How many waiting deadlines the notice names; the others are one link away.
const WAITING_NAMED: usize = 5;

/// The deadlines that need a responsible person, whatever the filters of the list (#519).
#[derive(Serialize)]
pub(super) struct Waiting {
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

pub(super) fn waiting_rows(waiting: Vec<Deadline>, cases: &[CaseOption]) -> Waiting {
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
pub(super) struct RecountRow {
    id: i64,
    title: String,
    case_label: String,
    fatal_deadline: civil::Date,
    criminal_fatal_date: Option<civil::Date>,
}

pub(super) fn recount_rows(found: Vec<Recount>, cases: &[CaseOption]) -> Vec<RecountRow> {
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

/// Civil counts in cases without a practice area (#519): how many, and the nearest of them. Only whoever may edit cases
/// gets the way to fill in the area.
#[derive(Serialize)]
pub(super) struct WithoutArea {
    total: usize,
    can_edit_cases: bool,
    nearest: Vec<WithoutAreaRow>,
}

#[derive(Serialize)]
struct WithoutAreaRow {
    id: i64,
    legal_case_id: i64,
    title: String,
    case_label: String,
    fatal_deadline: civil::Date,
}

/// The rows the page can show; past them the total still says how many there are.
const WITHOUT_AREA_SENT: usize = 50;

pub(super) fn without_area_rows(found: Vec<Deadline>, cases: &[CaseOption], can_edit_cases: bool) -> WithoutArea {
    let label = |id: i64| cases.iter().find(|c| c.id == id).map(case_label).unwrap_or_default();
    let total = found.len();
    let nearest = found
        .into_iter()
        .take(WITHOUT_AREA_SENT)
        .map(|deadline| WithoutAreaRow {
            id: deadline.id,
            legal_case_id: deadline.legal_case_id,
            case_label: label(deadline.legal_case_id),
            title: deadline.title,
            fatal_deadline: deadline.fatal_deadline,
        })
        .collect();
    WithoutArea {
        total,
        can_edit_cases,
        nearest,
    }
}

pub(super) fn case_label(case: &CaseOption) -> String {
    case.case_number.clone().unwrap_or_else(|| case.title.clone())
}
