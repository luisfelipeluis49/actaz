//! What the versions of a fee agreement come to on a day.
use laravel::time::civil::Date;

use super::month::Month;

pub const MONTHLY: &str = "contratual_mensal";
pub const FIXED: &str = "contratual_fixo";

/// Comes on top of every other fee. The queue does not have it, because no calendar makes it due.
pub const SUCCESS: &str = "exito";

/// One version of the fee agreement.
#[derive(Debug, Clone)]
pub struct Terms {
    pub version: i32,
    pub fee_kind: String,
    pub amount_cents: i64,
    pub effective_on: Date,
    /// On top of the fee agreed before, or in its place. `None`: nobody was asked.
    pub adds: Option<bool>,
    /// The versions whose place it takes, when a person ticked them. `None`: all before it, except success fees.
    pub replaced: Option<Vec<i32>>,
    /// Who agreed it.
    pub client_id: Option<i64>,
}

impl Terms {
    pub(super) fn is_success(&self) -> bool {
        self.fee_kind == SUCCESS
    }

    /// A new success fee takes the place of the success fee before it, as a new price for hours does.
    fn replaces(&self, own: &Self) -> bool {
        if self.adds == Some(true) {
            return false;
        }
        match &self.replaced {
            Some(versions) => versions.contains(&own.version),
            None => self.is_success() == own.is_success(),
        }
    }
}

/// The days of one version.
#[derive(Debug, Clone, Copy)]
pub struct Period<'a> {
    pub terms: &'a Terms,
    /// The day on which something else took its place, which can be before it began.
    pub end: Option<Date>,
}

impl Period<'_> {
    /// Replaced before it began: a mistake, or an agreement that never came to be.
    pub fn is_void(&self) -> bool {
        self.end.is_some_and(|end| end <= self.terms.effective_on)
    }

    /// It is in force on the day, or it was before.
    pub(super) fn has_begun(&self, day: Date) -> bool {
        self.terms.effective_on <= day && !self.is_void()
    }

    pub fn covers(&self, day: Date) -> bool {
        self.terms.effective_on <= day && self.end.is_none_or(|end| day < end)
    }
}

/// For each version, whether it took the place of each older one, also through one in between: who replaces a
/// correction does not bring back what it had corrected.
pub(super) fn takeovers(terms: &[Terms]) -> Vec<Vec<bool>> {
    let mut taken: Vec<Vec<bool>> = Vec::new();
    for (index, later) in terms.iter().enumerate() {
        let direct: Vec<bool> = terms[..index].iter().map(|own| later.replaces(own)).collect();
        let through = |own: usize| (own + 1..index).any(|between| direct[between] && taken[between][own]);
        let row = (0..index).map(|own| direct[own] || through(own)).collect();
        taken.push(row);
    }
    taken
}

/// The days of every version, in the order in which they were agreed. This is the one rule of what is in force.
pub fn periods(terms: &[Terms]) -> Vec<Period<'_>> {
    let taken = takeovers(terms);
    let end = |own: usize| {
        let later = (own + 1..terms.len()).filter(|later| taken[*later][own]);
        later.map(|later| terms[later].effective_on).min()
    };
    let period = |(own, terms)| Period { terms, end: end(own) };
    terms.iter().enumerate().map(period).collect()
}

/// Two clients would owe a price for the same month, which only one invoice can have.
pub fn mixes_clients(terms: &[Terms]) -> bool {
    let monthly = periods(terms)
        .into_iter()
        .filter(|period| period.terms.fee_kind == MONTHLY && !period.is_void());
    let monthly: Vec<Period<'_>> = monthly.collect();
    let before = |one: &Period<'_>, other: &Period<'_>| one.end.is_none_or(|end| other.terms.effective_on < end);
    let mixes = |one: &Period<'_>, other: &Period<'_>| {
        !same_client(one.terms.client_id, other.terms.client_id) && before(one, other) && before(other, one)
    };
    let pairs = monthly.iter().enumerate();
    pairs
        .into_iter()
        .any(|(index, one)| monthly[..index].iter().any(|other| mixes(one, other)))
}

/// Nobody named on one of the sides is no other client.
pub(super) fn same_client(one: Option<i64>, other: Option<i64>) -> bool {
    one.zip(other).is_none_or(|(one, other)| one == other)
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
    fn with(mut self, terms: &Terms) -> Self {
        self.begun = true;
        match terms.fee_kind.as_str() {
            MONTHLY => {
                self.monthly_cents += terms.amount_cents;
                self.monthly_version = terms.version;
                self.monthly_client = terms.client_id;
            }
            FIXED => self.fixed = true,
            _ => self.hourly = true,
        }
        self
    }

    /// The fee pays for the hours worked on this day.
    pub fn covers_hours(&self) -> bool {
        (self.monthly_cents > 0 || self.fixed) && !self.hourly
    }
}

fn all<'a>(periods: impl Iterator<Item = Period<'a>>) -> InForce {
    periods.fold(InForce::default(), |fee, period| fee.with(period.terms))
}

/// `terms` without the success fees.
pub fn in_force(terms: &[Terms], day: Date) -> InForce {
    all(periods(terms).into_iter().filter(|period| period.covers(day)))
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
        let before = periods(&terms[..*index]).into_iter();
        let before = all(before.filter(|period| period.end.is_none()));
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
