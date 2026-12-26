//! The fees that a new version of an agreement can take the place of (#519, ADR 0099).
use std::collections::BTreeMap;

use serde::Serialize;

use super::fixed::FixedFees;
use super::terms::{FIXED, Terms, periods};

/// A fee that no later version replaced, whatever its day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StandingFee {
    /// More than one when the same client agreed a fixed fee on top of another: together they are one fee.
    pub versions: Vec<i32>,
    pub fee_kind: String,
    pub amount_cents: i64,
    pub client_id: Option<i64>,
}

impl StandingFee {
    /// What a form names it by. Another number means that the fee changed since the page was shown.
    pub fn newest(&self) -> i32 {
        self.versions.last().copied().unwrap_or_default()
    }
}

/// `terms` by version, with the success fees or without them.
pub fn standing(terms: &[Terms]) -> Vec<StandingFee> {
    let fixed = FixedFees::by_version(terms);
    let mut fees = BTreeMap::<i32, StandingFee>::new();
    for terms in periods(terms)
        .iter()
        .filter(|period| period.end.is_none())
        .map(|own| own.terms)
    {
        let first = if terms.fee_kind == FIXED {
            fixed.version_of(terms.version)
        } else {
            terms.version
        };
        let fee = fees.entry(first).or_insert_with(|| StandingFee {
            versions: Vec::new(),
            fee_kind: terms.fee_kind.clone(),
            amount_cents: 0,
            client_id: terms.client_id,
        });
        fee.versions.push(terms.version);
        fee.amount_cents += terms.amount_cents;
    }
    fees.into_values().collect()
}

/// The versions that a person ticked, by the newest version of each fee. `None` when it is not clear which fees are
/// meant: nothing is ticked, or something that no longer stands so.
pub fn ticked(standing: &[StandingFee], newest: &[i32]) -> Option<Vec<i32>> {
    let known = |version: &i32| standing.iter().any(|fee| fee.newest() == *version);
    if newest.is_empty() || !newest.iter().all(known) {
        return None;
    }
    let meant = standing.iter().filter(|fee| newest.contains(&fee.newest()));
    Some(meant.flat_map(|fee| fee.versions.iter().copied()).collect())
}
