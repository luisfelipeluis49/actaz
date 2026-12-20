use laravel::time::civil::Date;
use serde::Serialize;

use super::{DIMENSIONS, Fact, Group, MIN_CELL, Names, Summary, aggregate, count, distribution, summarize};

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

/// Keeps facts whose outcome date is in `[from, until)` and, if given, whose responsible member and client polo match.
pub fn filter(facts: Vec<Fact>, from: Date, until: Date, responsible: Option<i64>, polo: Option<&str>) -> Vec<Fact> {
    facts
        .into_iter()
        .filter(|fact| fact.outcome_at >= from && fact.outcome_at < until)
        .filter(|fact| responsible.is_none_or(|id| fact.responsible == Some(id)))
        .filter(|fact| polo.is_none_or(|p| fact.client_polo.as_deref() == Some(p)))
        .collect()
}
