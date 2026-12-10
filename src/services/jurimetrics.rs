//! Jurimetrics over the firm's own case history (#71, ADR 0071). Historical statistics only: no model, no LLM, no legal
//! advice. Every fact comes from cases the viewer may see (`LegalCase::visible_to`), so a sealed or confidential case
//! the viewer cannot see changes no count. Groups smaller than [`MIN_CELL`] are dropped, and nothing here carries a
//! case title, a client name or any sealed text: only counts, enum keys, basis points and member names.
//!
//! Definitions (see the ADR): outcomes are recorded from the firm's client's side.
//! - *Êxito*: `procedente` or `parcialmente_procedente`, over the cases decided on the merits (those two plus
//!   `improcedente`).
//! - *Acordo*: `acordo` over every case with a recorded outcome.
//! - *Duração*: whole days from `opened_on` to `outcome_at`, over cases that have both.

use std::collections::{BTreeMap, HashMap};

use laravel::db::query;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::LegalCase;
use crate::support::practice_areas::PRACTICE_AREAS;

/// Groups with fewer cases than this are never shown (min-cell suppression).
pub const MIN_CELL: i64 = 5;
/// An estimate needs at least this many similar cases decided on the merits.
pub const MIN_SAMPLE: i64 = 10;
/// z for a 95% two-sided interval.
const Z95: f64 = 1.96;

/// Outcomes that count as a win for the firm's client.
const SUCCESS: [&str; 2] = ["procedente", "parcialmente_procedente"];
/// Outcomes decided on the merits: the denominator of the success rate.
const MERITS: [&str; 3] = ["procedente", "parcialmente_procedente", "improcedente"];

/// One closed case with an outcome. Holds no title, no client name and no free text.
#[derive(Clone, Debug)]
pub struct Fact {
    pub case_id: i64,
    pub area: Option<String>,
    pub court: Option<String>,
    pub district: Option<String>,
    pub phase: Option<String>,
    pub responsible: Option<i64>,
    /// `pf` or `pj`, from the linked contact.
    pub client_kind: Option<&'static str>,
    pub outcome: String,
    pub outcome_at: Date,
    pub opened_on: Option<Date>,
}

impl Fact {
    fn is_success(&self) -> bool {
        SUCCESS.contains(&self.outcome.as_str())
    }

    fn is_merits(&self) -> bool {
        MERITS.contains(&self.outcome.as_str())
    }

    /// Whole days from opening to outcome; `None` without an opening date or when the dates are out of order.
    fn duration_days(&self) -> Option<i64> {
        let opened = self.opened_on?;
        let days = i64::from(self.outcome_at.since(opened).ok()?.get_days());
        (days >= 0).then_some(days)
    }
}

/// The dimensions of the history, in display order.
pub const DIMENSIONS: [&str; 6] = ["area", "tribunal", "fase", "responsavel", "cliente", "periodo"];

/// Aggregates over a set of facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub n: i64,
    pub merits: i64,
    pub successes: i64,
    pub settlements: i64,
    /// Success rate over the merits cases, in basis points. `None` below [`MIN_CELL`] merits cases.
    pub success_bp: Option<i64>,
    /// Wilson 95% interval of the success rate, in basis points.
    pub success_low_bp: Option<i64>,
    pub success_high_bp: Option<i64>,
    /// Settlements over every case with an outcome, in basis points.
    pub settlement_bp: Option<i64>,
    /// Average days to outcome. `None` below [`MIN_CELL`] cases with both dates.
    pub average_days: Option<i64>,
}

/// Summarises `facts`. Rates below the small-cell floor are `None`.
pub fn summarize(facts: &[&Fact]) -> Summary {
    let n = count(facts.len());
    let merits = count(facts.iter().filter(|fact| fact.is_merits()).count());
    let successes = count(facts.iter().filter(|fact| fact.is_success()).count());
    let settlements = count(facts.iter().filter(|fact| fact.outcome == "acordo").count());
    let durations: Vec<i64> = facts.iter().filter_map(|fact| fact.duration_days()).collect();
    let duration_count = count(durations.len());
    let average_days = (duration_count >= MIN_CELL).then(|| durations.iter().sum::<i64>() / duration_count);

    let enough_merits = merits >= MIN_CELL;
    let (low, high) = if enough_merits {
        let (low, high) = wilson_bp(successes, merits);
        (Some(low), Some(high))
    } else {
        (None, None)
    };
    Summary {
        n,
        merits,
        successes,
        settlements,
        success_bp: enough_merits.then(|| rate_bp(successes, merits)),
        success_low_bp: low,
        success_high_bp: high,
        settlement_bp: (n >= MIN_CELL).then(|| rate_bp(settlements, n)),
        average_days,
    }
}

fn count(len: usize) -> i64 {
    i64::try_from(len).unwrap_or(i64::MAX)
}

/// `numerator / denominator` in basis points, rounded half up. Zero when the denominator is not positive.
pub fn rate_bp(numerator: i64, denominator: i64) -> i64 {
    if denominator <= 0 {
        return 0;
    }
    (numerator * 20_000 + denominator) / (2 * denominator)
}

/// Wilson score interval (z = 1.96) for `successes` out of `n`, in basis points: `(low, high)`.
/// Returns `(0, 0)` for `n <= 0`. Statistics only, so `f64` is fine here; money never goes through it.
pub fn wilson_bp(successes: i64, n: i64) -> (i64, i64) {
    if n <= 0 {
        return (0, 0);
    }
    let successes = successes.clamp(0, n);
    let n_f = to_f64(n);
    let p = to_f64(successes) / n_f;
    let z2 = Z95 * Z95;
    let denominator = 1.0 + z2 / n_f;
    let centre = (p + z2 / (2.0 * n_f)) / denominator;
    let margin = Z95 * (p * (1.0 - p) / n_f + z2 / (4.0 * n_f * n_f)).sqrt() / denominator;
    let to_bp = |value: f64| -> i64 { to_i64((value.clamp(0.0, 1.0) * 10_000.0).round()) };
    (to_bp(centre - margin), to_bp(centre + margin))
}

#[allow(clippy::cast_precision_loss)]
fn to_f64(value: i64) -> f64 {
    value as f64
}

#[allow(clippy::cast_possible_truncation)]
fn to_i64(value: f64) -> i64 {
    value as i64
}

/// One row of a dimension table.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Group {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub summary: Summary,
}

/// Names the groups that are not self-describing: member names by user id.
pub type Names = HashMap<i64, String>;

fn area_label(slug: &str) -> String {
    PRACTICE_AREAS
        .iter()
        .find(|(key, _)| *key == slug)
        .map_or_else(|| slug.to_owned(), |(_, title)| (*title).to_owned())
}

fn phase_label(phase: &str) -> &'static str {
    match phase {
        "knowledge" => "Conhecimento",
        "appeal" => "Recursal",
        "enforcement" => "Execução",
        "closed" => "Encerrada",
        _ => "Outra",
    }
}

/// The group a fact falls in for one dimension, as `(sort key, label)`. `None` drops the fact from the table.
fn group_of(fact: &Fact, dimension: &str, names: &Names) -> (String, String) {
    const NONE: &str = "Não informado";
    match dimension {
        "area" => fact.area.as_deref().map_or_else(
            || ("~".to_owned(), NONE.to_owned()),
            |slug| (slug.to_owned(), area_label(slug)),
        ),
        "tribunal" => {
            let parts: Vec<&str> = [fact.court.as_deref(), fact.district.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if parts.is_empty() {
                ("~".to_owned(), NONE.to_owned())
            } else {
                let label = parts.join(" · ");
                (label.clone(), label)
            }
        }
        "fase" => fact.phase.as_deref().map_or_else(
            || ("~".to_owned(), NONE.to_owned()),
            |phase| (phase.to_owned(), phase_label(phase).to_owned()),
        ),
        "responsavel" => fact.responsible.map_or_else(
            || ("~".to_owned(), "Sem responsável".to_owned()),
            |id| {
                (
                    format!("{id:020}"),
                    names.get(&id).cloned().unwrap_or_else(|| "Ex-membro".to_owned()),
                )
            },
        ),
        "cliente" => match fact.client_kind {
            Some("pf") => ("pf".to_owned(), "Pessoa física".to_owned()),
            Some(_) => ("pj".to_owned(), "Pessoa jurídica".to_owned()),
            None => ("~".to_owned(), NONE.to_owned()),
        },
        _ => {
            let key = format!("{:04}-{:02}", fact.outcome_at.year(), fact.outcome_at.month());
            let label = format!("{:02}/{:04}", fact.outcome_at.month(), fact.outcome_at.year());
            (key, label)
        }
    }
}

/// Groups `facts` by `dimension`, drops every group with fewer than [`MIN_CELL`] cases, and orders the rest by size
/// (largest first), then label. No placeholder row marks a dropped group, so the table does not reveal how many
/// small groups there were.
pub fn aggregate(facts: &[Fact], dimension: &str, names: &Names) -> Vec<Group> {
    let mut buckets: BTreeMap<String, (String, Vec<&Fact>)> = BTreeMap::new();
    for fact in facts {
        let (key, label) = group_of(fact, dimension, names);
        buckets.entry(key).or_insert_with(|| (label, Vec::new())).1.push(fact);
    }
    let mut groups: Vec<Group> = buckets
        .into_iter()
        .filter(|(_, (_, members))| count(members.len()) >= MIN_CELL)
        .map(|(key, (label, members))| Group {
            key,
            label,
            summary: summarize(&members),
        })
        .collect();
    if dimension == "periodo" {
        groups.sort_by(|a, b| a.key.cmp(&b.key));
    } else {
        groups.sort_by(|a, b| b.summary.n.cmp(&a.summary.n).then_with(|| a.label.cmp(&b.label)));
    }
    groups
}

/// How many cases ended in each outcome, small cells dropped. Order follows `OUTCOMES`.
pub fn distribution(facts: &[Fact]) -> Vec<(String, i64)> {
    crate::models::legal_case::OUTCOMES
        .iter()
        .filter_map(|outcome| {
            let n = count(facts.iter().filter(|fact| fact.outcome == *outcome).count());
            (n >= MIN_CELL).then(|| ((*outcome).to_owned(), n))
        })
        .collect()
}

/// The whole picture for a set of facts. With fewer than [`MIN_CELL`] cases overall nothing is reported at all.
#[derive(Serialize)]
pub struct Overview {
    pub total: Option<Summary>,
    pub distribution: Vec<DistributionRow>,
    pub dimensions: Vec<DimensionTable>,
}

#[derive(Serialize)]
pub struct DistributionRow {
    pub outcome: String,
    pub n: i64,
}

#[derive(Serialize)]
pub struct DimensionTable {
    pub key: &'static str,
    pub groups: Vec<Group>,
}

pub fn overview(facts: &[Fact], names: &Names) -> Overview {
    if count(facts.len()) < MIN_CELL {
        return Overview {
            total: None,
            distribution: Vec::new(),
            dimensions: DIMENSIONS
                .iter()
                .map(|key| DimensionTable {
                    key,
                    groups: Vec::new(),
                })
                .collect(),
        };
    }
    let all: Vec<&Fact> = facts.iter().collect();
    Overview {
        total: Some(summarize(&all)),
        distribution: distribution(facts)
            .into_iter()
            .map(|(outcome, n)| DistributionRow { outcome, n })
            .collect(),
        dimensions: DIMENSIONS
            .iter()
            .map(|key| DimensionTable {
                key,
                groups: aggregate(facts, key, names),
            })
            .collect(),
    }
}

/// Keeps facts whose outcome date is in `[from, until)` and, if given, whose responsible member matches.
pub fn filter(facts: Vec<Fact>, from: Date, until: Date, responsible: Option<i64>) -> Vec<Fact> {
    facts
        .into_iter()
        .filter(|fact| fact.outcome_at >= from && fact.outcome_at < until)
        .filter(|fact| responsible.is_none_or(|id| fact.responsible == Some(id)))
        .collect()
}

/// What the estimate is based on.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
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

/// Estimate for an open case in `area` at `court`: the rate among similar closed cases (same area and court, falling
/// back to the area alone). `None` means "amostra insuficiente": the page shows no number, no sample size and no
/// interval, so a thin sample is never read as a prediction. `exclude_case_id` keeps the case itself out.
pub fn estimate(facts: &[Fact], exclude_case_id: i64, area: Option<&str>, court: Option<&str>) -> Option<Estimate> {
    let area = area?;
    let same_area: Vec<&Fact> = facts
        .iter()
        .filter(|fact| fact.case_id != exclude_case_id && fact.area.as_deref() == Some(area))
        .collect();
    if let Some(court) = court {
        let narrow: Vec<&Fact> = same_area
            .iter()
            .copied()
            .filter(|fact| fact.court.as_deref() == Some(court))
            .collect();
        if let Some(found) = build_estimate(&narrow, Basis::AreaCourt) {
            return Some(found);
        }
    }
    build_estimate(&same_area, Basis::Area)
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

#[cfg(test)]
mod tests {
    use laravel::time::civil;

    use super::*;

    fn fact(id: i64, outcome: &str, area: &str, court: &str) -> Fact {
        Fact {
            case_id: id,
            area: Some(area.to_owned()),
            court: Some(court.to_owned()),
            district: None,
            phase: Some("knowledge".to_owned()),
            responsible: Some(1),
            client_kind: Some("pf"),
            outcome: outcome.to_owned(),
            outcome_at: civil::date(2026, 6, 10),
            opened_on: Some(civil::date(2026, 6, 1)),
        }
    }

    fn many(count: i64, outcome: &str, area: &str, court: &str, from_id: i64) -> Vec<Fact> {
        (0..count).map(|i| fact(from_id + i, outcome, area, court)).collect()
    }

    #[test]
    fn wilson_matches_the_published_values() {
        // z = 1.96. 0/10 -> [0, 27.75%], 5/10 -> [23.66%, 76.34%], 10/10 -> [72.25%, 100%].
        assert_eq!(wilson_bp(0, 10), (0, 2775));
        assert_eq!(wilson_bp(5, 10), (2366, 7634));
        assert_eq!(wilson_bp(10, 10), (7225, 10000));
        assert_eq!(wilson_bp(8, 10), (4902, 9433));
    }

    #[test]
    fn wilson_stays_inside_the_unit_interval_and_handles_empty() {
        assert_eq!(wilson_bp(0, 0), (0, 0));
        assert_eq!(wilson_bp(-3, 10).0, 0);
        assert_eq!(wilson_bp(30, 10).1, 10000);
    }

    #[test]
    fn rates_round_half_up_in_basis_points() {
        assert_eq!(rate_bp(1, 3), 3333);
        assert_eq!(rate_bp(2, 3), 6667);
        assert_eq!(rate_bp(1, 8), 1250);
        assert_eq!(rate_bp(0, 0), 0);
    }

    #[test]
    fn summary_defines_success_over_merits_and_settlement_over_all() {
        let mut facts = many(3, "procedente", "a", "tj", 1);
        facts.extend(many(1, "parcialmente_procedente", "a", "tj", 10));
        facts.extend(many(2, "improcedente", "a", "tj", 20));
        facts.extend(many(4, "acordo", "a", "tj", 30));
        let refs: Vec<&Fact> = facts.iter().collect();
        let summary = summarize(&refs);
        assert_eq!(
            (summary.n, summary.merits, summary.successes, summary.settlements),
            (10, 6, 4, 4)
        );
        assert_eq!(summary.success_bp, Some(6667));
        assert_eq!(summary.settlement_bp, Some(4000));
        assert_eq!(summary.average_days, Some(9));
    }

    #[test]
    fn rates_are_withheld_below_the_small_cell_floor() {
        let facts = many(4, "procedente", "a", "tj", 1);
        let refs: Vec<&Fact> = facts.iter().collect();
        let summary = summarize(&refs);
        assert_eq!(summary.n, 4);
        assert_eq!(
            (summary.success_bp, summary.settlement_bp, summary.average_days),
            (None, None, None)
        );
        assert_eq!((summary.success_low_bp, summary.success_high_bp), (None, None));
    }

    #[test]
    fn groups_below_five_cases_are_dropped_without_a_placeholder() {
        let mut facts = many(5, "procedente", "direito-do-trabalho", "TRT", 1);
        facts.extend(many(4, "improcedente", "direito-tributario", "TRF", 100));
        let groups = aggregate(&facts, "area", &Names::new());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label, "Direito do Trabalho");
        assert_eq!(groups[0].summary.n, 5);
    }

    #[test]
    fn overview_reports_nothing_when_the_whole_history_is_tiny() {
        let facts = many(4, "procedente", "a", "tj", 1);
        let overview = overview(&facts, &Names::new());
        assert!(overview.total.is_none());
        assert!(overview.distribution.is_empty());
        assert!(overview.dimensions.iter().all(|table| table.groups.is_empty()));
    }

    #[test]
    fn distribution_drops_small_cells_and_keeps_outcome_order() {
        let mut facts = many(6, "acordo", "a", "tj", 1);
        facts.extend(many(5, "procedente", "a", "tj", 10));
        facts.extend(many(2, "outro", "a", "tj", 20));
        let rows = distribution(&facts);
        assert_eq!(rows, vec![("procedente".to_owned(), 5), ("acordo".to_owned(), 6)]);
    }

    #[test]
    fn estimate_needs_ten_merits_cases_and_prefers_area_and_court() {
        let mut facts = many(6, "procedente", "a", "tj", 1);
        facts.extend(many(4, "improcedente", "a", "tj", 10));
        facts.extend(many(10, "improcedente", "a", "outro-tribunal", 30));
        let found = estimate(&facts, 999, Some("a"), Some("tj")).expect("ten similar cases");
        assert_eq!(found.basis, Basis::AreaCourt);
        assert_eq!((found.sample, found.success_bp), (10, 6000));
        assert_eq!((found.low_bp, found.high_bp), (3127, 8318));
    }

    #[test]
    fn estimate_falls_back_to_the_area_and_never_reports_a_thin_sample() {
        let mut facts = many(9, "procedente", "a", "tj", 1);
        facts.extend(many(5, "improcedente", "a", "outro-tribunal", 30));
        let found = estimate(&facts, 999, Some("a"), Some("tj")).expect("fourteen in the area");
        assert_eq!(found.basis, Basis::Area);
        assert_eq!(found.sample, 14);
        assert!(estimate(&facts[..9], 999, Some("a"), Some("tj")).is_none());
        assert!(estimate(&facts, 999, Some("outra-area"), Some("tj")).is_none());
        assert!(estimate(&facts, 999, None, Some("tj")).is_none());
    }

    #[test]
    fn estimate_excludes_the_selected_case_itself() {
        let facts = many(10, "procedente", "a", "tj", 1);
        assert!(estimate(&facts, 3, Some("a"), Some("tj")).is_none());
        assert!(estimate(&facts, 99, Some("a"), Some("tj")).is_some());
    }

    #[test]
    fn filter_applies_period_and_responsible() {
        let mut facts = many(3, "procedente", "a", "tj", 1);
        facts[0].responsible = Some(2);
        facts[1].outcome_at = civil::date(2025, 1, 1);
        let kept = filter(facts, civil::date(2026, 6, 1), civil::date(2026, 7, 1), Some(1));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].case_id, 3);
    }
}
