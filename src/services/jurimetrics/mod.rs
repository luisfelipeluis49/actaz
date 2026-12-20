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

use laravel::time::civil::Date;
use serde::Serialize;

use crate::support::practice_areas::PRACTICE_AREAS;

mod estimate;
mod overview;

pub use estimate::{Basis, Estimate, estimate, load_facts};
pub use overview::{DimensionTable, DistributionRow, Overview, filter, overview};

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
    pub client_polo: Option<String>,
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
pub const DIMENSIONS: [&str; 7] = ["area", "tribunal", "fase", "polo", "responsavel", "cliente", "periodo"];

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

fn polo_label(polo: &str) -> &'static str {
    match polo {
        "ativo" => "Polo ativo",
        "passivo" => "Polo passivo",
        "terceiro" => "Terceiro",
        _ => "Outro",
    }
}

const NO_VALUE: &str = "Não informado";

fn ungrouped() -> (String, String) {
    ("~".to_owned(), NO_VALUE.to_owned())
}

/// The group a fact falls in for one dimension, as `(sort key, label)`. `None` drops the fact from the table.
fn group_of(fact: &Fact, dimension: &str, names: &Names) -> (String, String) {
    match dimension {
        "area" => fact
            .area
            .as_deref()
            .map_or_else(ungrouped, |slug| (slug.to_owned(), area_label(slug))),
        "tribunal" => court_group(fact),
        "fase" => fact
            .phase
            .as_deref()
            .map_or_else(ungrouped, |phase| (phase.to_owned(), phase_label(phase).to_owned())),
        "polo" => fact
            .client_polo
            .as_deref()
            .map_or_else(ungrouped, |polo| (polo.to_owned(), polo_label(polo).to_owned())),
        "responsavel" => responsible_group(fact, names),
        "cliente" => match fact.client_kind {
            Some("pf") => ("pf".to_owned(), "Pessoa física".to_owned()),
            Some(_) => ("pj".to_owned(), "Pessoa jurídica".to_owned()),
            None => ungrouped(),
        },
        _ => {
            let key = format!("{:04}-{:02}", fact.outcome_at.year(), fact.outcome_at.month());
            let label = format!("{:02}/{:04}", fact.outcome_at.month(), fact.outcome_at.year());
            (key, label)
        }
    }
}

fn court_group(fact: &Fact) -> (String, String) {
    let parts: Vec<&str> = [fact.court.as_deref(), fact.district.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return ungrouped();
    }
    let label = parts.join(" · ");
    (label.clone(), label)
}

fn responsible_group(fact: &Fact, names: &Names) -> (String, String) {
    fact.responsible.map_or_else(
        || ("~".to_owned(), "Sem responsável".to_owned()),
        |id| {
            (
                format!("{id:020}"),
                names.get(&id).cloned().unwrap_or_else(|| "Ex-membro".to_owned()),
            )
        },
    )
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

#[cfg(test)]
mod tests;
