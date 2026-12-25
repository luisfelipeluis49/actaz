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

impl Terms {
    /// Comes on top of what was agreed before. Everything else takes its place.
    pub(super) fn adds_up(&self) -> bool {
        self.adds == Some(true)
    }

    /// Takes the place of an older version before that one began, which was then never in force.
    pub(super) fn overtakes(&self, own: &Self) -> bool {
        self.version > own.version && !self.adds_up() && self.effective_on <= own.effective_on
    }
}

/// The fee of a case on one day. See [`super::fixed::FixedFees`] for its fixed fees.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InForce {
    /// A version had begun.
    pub begun: bool,
    /// 0 without a monthly fee.
    pub monthly_cents: i64,
    pub monthly_version: i32,
    pub monthly_client: Option<i64>,
    pub fixed: bool,
    pub hourly: bool,
}

impl InForce {
    fn with(self, terms: &Terms) -> Self {
        let mut fee = if terms.adds_up() { self } else { Self::default() };
        fee.begun = true;
        match terms.fee_kind.as_str() {
            MONTHLY => {
                fee.monthly_cents += terms.amount_cents;
                fee.monthly_version = terms.version;
                fee.monthly_client = terms.client_id;
            }
            FIXED => fee.fixed = true,
            _ => fee.hourly = true,
        }
        fee
    }

    /// The fee pays for the hours worked on this day.
    pub fn covers_hours(&self) -> bool {
        (self.monthly_cents > 0 || self.fixed) && !self.hourly
    }
}

fn all<'a>(terms: impl Iterator<Item = &'a Terms>) -> InForce {
    terms.fold(InForce::default(), InForce::with)
}

/// The versions that had begun on the day, in the order they were agreed, without those that never came into force.
pub(super) fn begun(terms: &[Terms], day: Date) -> impl Iterator<Item = &Terms> {
    let overtaken = |own: &Terms| terms.iter().any(|later| later.overtakes(own));
    terms
        .iter()
        .filter(move |own| own.effective_on <= day && !overtaken(own))
}

pub fn in_force(terms: &[Terms], day: Date) -> InForce {
    all(begun(terms, day))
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
        let had_fixed = terms[..*index].iter().any(|terms| terms.fee_kind == FIXED);
        let fixed = version.fee_kind == FIXED;
        version.adds.is_none() && (before.fixed || fixed && (before.monthly_cents > 0 || had_fixed))
    };
    let begun = |(_, version): &(usize, &Terms)| version.effective_on <= today;
    terms
        .iter()
        .enumerate()
        .filter(begun)
        .find(unclear)
        .map(|(_, terms)| terms)
}
