use std::collections::HashMap;

use laravel::db::query;
use serde::Serialize;

use super::{Fact, MIN_SAMPLE, count, rate_bp, wilson_bp};
use crate::models::LegalCase;

/// What the estimate is based on.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Same practice area, same court and same client polo.
    AreaCourtPolo,
    /// Same practice area and same client polo.
    AreaPolo,
    /// Same practice area and same court.
    AreaCourt,
    /// Same practice area only (the fallback).
    Area,
}

/// Empirical rate among similar closed cases. Never produced below [`MIN_SAMPLE`].
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Estimate {
    pub basis: Basis,
    /// Similar cases decided on the merits: the sample behind the rate and the interval.
    pub sample: i64,
    pub success_bp: i64,
    pub low_bp: i64,
    pub high_bp: i64,
    /// Settlement rate over every similar case with an outcome.
    pub settlement_bp: i64,
    /// Every similar case with an outcome (the denominator of the settlement rate).
    pub similar: i64,
}

/// Estimate for an open case in `area` at `court` and `polo`: narrows by `(area, court, polo)` -> `(area, polo)` ->
/// `(area, court)` -> `(area)`. `None` means "amostra insuficiente": the page shows no number, no sample size and no
/// interval, so a thin sample is never read as a prediction. `exclude_case_id` keeps the case itself out.
pub fn estimate(
    facts: &[Fact],
    exclude_case_id: i64,
    area: Option<&str>,
    court: Option<&str>,
    polo: Option<&str>,
) -> Option<Estimate> {
    let area = area?;
    let same_area: Vec<&Fact> = facts
        .iter()
        .filter(|fact| fact.case_id != exclude_case_id && fact.area.as_deref() == Some(area))
        .collect();
    if let (Some(court), Some(polo)) = (court, polo)
        && let Some(found) = try_narrow(&same_area, Some(court), Some(polo), Basis::AreaCourtPolo)
    {
        return Some(found);
    }
    if let Some(polo) = polo
        && let Some(found) = try_narrow(&same_area, None, Some(polo), Basis::AreaPolo)
    {
        return Some(found);
    }
    if let Some(court) = court
        && let Some(found) = try_narrow(&same_area, Some(court), None, Basis::AreaCourt)
    {
        return Some(found);
    }
    build_estimate(&same_area, Basis::Area)
}

fn try_narrow(same_area: &[&Fact], court: Option<&str>, polo: Option<&str>, basis: Basis) -> Option<Estimate> {
    let narrow: Vec<&Fact> = same_area
        .iter()
        .copied()
        .filter(|fact| court.is_none_or(|c| fact.court.as_deref() == Some(c)))
        .filter(|fact| polo.is_none_or(|p| fact.client_polo.as_deref() == Some(p)))
        .collect();
    build_estimate(&narrow, basis)
}

fn build_estimate(similar: &[&Fact], basis: Basis) -> Option<Estimate> {
    let merits = count(similar.iter().filter(|fact| fact.is_merits()).count());
    if merits < MIN_SAMPLE {
        return None;
    }
    let successes = count(similar.iter().filter(|fact| fact.is_success()).count());
    let settlements = count(similar.iter().filter(|fact| fact.outcome == "acordo").count());
    let all = count(similar.len());
    let (low_bp, high_bp) = wilson_bp(successes, merits);
    Some(Estimate {
        basis,
        sample: merits,
        success_bp: rate_bp(successes, merits),
        low_bp,
        high_bp,
        settlement_bp: rate_bp(settlements, all),
        similar: all,
    })
}

#[derive(laravel::db::FromRow)]
struct ContactKind {
    id: i64,
    is_company: bool,
}

/// Every case with an outcome that this user may see, in this firm. Sealed and confidential cases the user cannot see
/// are filtered in SQL by `LegalCase::visible_to`, before anything is counted.
pub async fn load_facts(user_id: i64, firm_id: i64) -> laravel::Result<Vec<Fact>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::outcome.is_not_null())
        .get()
        .await?;
    let kinds: HashMap<i64, bool> = query!("SELECT id, is_company FROM contacts WHERE firm_id = {firm_id}")
        .select_as::<ContactKind>()
        .await?
        .into_iter()
        .map(|row| (row.id, row.is_company))
        .collect();
    Ok(cases
        .into_iter()
        .filter_map(|case| {
            let (outcome, outcome_at) = (case.outcome?, case.outcome_at?);
            Some(Fact {
                case_id: case.id,
                area: case.practice_area,
                court: case.court,
                district: case.district,
                phase: case.phase,
                client_polo: case.client_polo,
                responsible: case.responsible_user_id,
                client_kind: case
                    .contact_id
                    .and_then(|id| kinds.get(&id))
                    .map(|company| if *company { "pj" } else { "pf" }),
                outcome,
                outcome_at,
                opened_on: case.opened_on,
            })
        })
        .collect())
}
