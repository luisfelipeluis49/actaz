//! What the versions of a fee agreement come to on a day.
use std::collections::BTreeMap;

use laravel::time::civil::Date;

use super::month::Month;

pub const MONTHLY: &str = "contratual_mensal";
pub const FIXED: &str = "contratual_fixo";

/// One version of the fee agreement. Success fees are not here: they come on top and replace nothing.
#[derive(Debug, Clone)]
pub struct Terms {
    pub version: i32,
    pub fee_kind: String,
    pub amount_cents: i64,
    pub effective_on: Date,
    /// On top of the fee agreed before, or in its place. `None`: nobody was asked.
    pub adds: Option<bool>,
    /// Who agreed it.
    pub client_id: Option<i64>,
}

/// The fee of a case on one day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InForce {
    /// A version had begun.
    pub begun: bool,
    /// 0 without a monthly fee.
    pub monthly_cents: i64,
    pub monthly_version: i32,
    pub monthly_client: Option<i64>,
    /// The whole fixed fee. It stays known after another kind took its place.
    pub fixed_cents: i64,
    pub fixed: bool,
    pub fixed_client: Option<i64>,
    /// The version with which this fixed fee began. A fixed fee after another kind, or one that another client agreed
    /// in the place of the old one, is a new fee: what was charged before belongs to the old one.
    pub fixed_version: i32,
    pub hourly: bool,
}

impl InForce {
    fn with(mut self, terms: &Terms) -> Self {
        let adds = terms.adds == Some(true);
        if !adds {
            self.monthly_cents = 0;
            self.hourly = false;
            self.fixed &= terms.fee_kind == FIXED;
        }
        self.begun = true;
        match terms.fee_kind.as_str() {
            MONTHLY => {
                self.monthly_cents += terms.amount_cents;
                self.monthly_version = terms.version;
                self.monthly_client = terms.client_id;
            }
            FIXED => {
                let goes_on = self.fixed && (adds || same_client(self.fixed_client, terms.client_id));
                if !goes_on {
                    self.fixed_version = terms.version;
                }
                let before = if goes_on && adds { self.fixed_cents } else { 0 };
                self.fixed_cents = before + terms.amount_cents;
                self.fixed_client = terms.client_id;
                self.fixed = true;
            }
            _ => self.hourly = true,
        }
        self
    }

    /// The fee pays for the hours worked on this day.
    pub fn covers_hours(&self) -> bool {
        (self.monthly_cents > 0 || self.fixed) && !self.hourly
    }
}

/// Nobody named on one of the sides is no other client.
pub(super) fn same_client(one: Option<i64>, other: Option<i64>) -> bool {
    one.zip(other).is_none_or(|(one, other)| one == other)
}

fn all<'a>(terms: impl Iterator<Item = &'a Terms>) -> InForce {
    terms.fold(InForce::default(), InForce::with)
}

/// The versions that had begun on the day, in the order they were agreed. One that a later version replaced before it
/// began was never in force.
fn begun(terms: &[Terms], day: Date) -> impl Iterator<Item = &Terms> {
    let overtaken = |own: &Terms| {
        terms.iter().any(|later| {
            later.version > own.version && later.adds != Some(true) && later.effective_on <= own.effective_on
        })
    };
    terms
        .iter()
        .filter(move |own| own.effective_on <= day && !overtaken(own))
}

pub fn in_force(terms: &[Terms], day: Date) -> InForce {
    all(begun(terms, day))
}

/// The day on which each fixed fee that is no longer in force ended, by the version with which it began.
pub fn fixed_ends(terms: &[Terms], day: Date) -> BTreeMap<i32, Date> {
    let mut ends = BTreeMap::new();
    let mut before = InForce::default();
    for version in begun(terms, day) {
        let after = before.with(version);
        if before.fixed && !(after.fixed && after.fixed_version == before.fixed_version) {
            ends.insert(before.fixed_version, version.effective_on);
        }
        before = after;
    }
    ends
}

/// The price of a month, billed or not: the fee on its first day, or the one that begins in it when there was none
/// before. A fee is never divided by days.
pub fn monthly_fee(terms: &[Terms], month: Month) -> Option<InForce> {
    let first = in_force(terms, month.first_day());
    let fee = if first.begun {
        first
    } else {
        in_force(terms, month.last_day())
    };
    (fee.monthly_cents > 0).then_some(fee)
}

/// The first version until this day that may have swallowed a fee, because nobody said whether it replaces the fee
/// before it. A new monthly or hourly price after a monthly one needs no answer: the months before it stay due.
pub fn unanswered(terms: &[Terms], today: Date) -> Option<&Terms> {
    let unclear = |(index, version): &(usize, &Terms)| {
        let before = all(terms[..*index].iter());
        let fixed = version.fee_kind == FIXED;
        version.adds.is_none() && (before.fixed || fixed && (before.monthly_cents > 0 || before.fixed_cents > 0))
    };
    let begun = |(_, version): &(usize, &Terms)| version.effective_on <= today;
    terms
        .iter()
        .enumerate()
        .filter(begun)
        .find(unclear)
        .map(|(_, terms)| terms)
}
