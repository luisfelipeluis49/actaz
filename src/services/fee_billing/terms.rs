//! What the versions of a fee agreement come to on a day.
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
    /// The day a fixed fee began again after another kind had taken its place. What was billed before is of the old one.
    pub fixed_since: Option<Date>,
    /// The day another kind took the place of the fixed fee.
    pub fixed_ended_on: Option<Date>,
    pub hourly: bool,
}

impl InForce {
    fn with(mut self, terms: &Terms) -> Self {
        if terms.adds != Some(true) {
            self.monthly_cents = 0;
            self.hourly = false;
            if self.fixed && terms.fee_kind != FIXED {
                self.fixed = false;
                self.fixed_ended_on = Some(terms.effective_on);
            }
        }
        self.begun = true;
        match terms.fee_kind.as_str() {
            MONTHLY => {
                self.monthly_cents += terms.amount_cents;
                self.monthly_version = terms.version;
                self.monthly_client = terms.client_id;
            }
            FIXED => {
                if self.fixed_ended_on.is_some() {
                    self.fixed_since = Some(terms.effective_on);
                    self.fixed_cents = 0;
                }
                let before = if terms.adds == Some(true) { self.fixed_cents } else { 0 };
                self.fixed_cents = before + terms.amount_cents;
                self.fixed_client = terms.client_id;
                self.fixed = true;
                self.fixed_ended_on = None;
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

fn all<'a>(terms: impl Iterator<Item = &'a Terms>) -> InForce {
    terms.fold(InForce::default(), InForce::with)
}

/// The versions that had begun on the day, in the order they were agreed.
pub fn in_force(terms: &[Terms], day: Date) -> InForce {
    all(terms.iter().filter(|terms| terms.effective_on <= day))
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
