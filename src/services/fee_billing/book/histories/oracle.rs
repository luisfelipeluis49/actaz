//! What the agreements of a history come to, worked out another way than the code: from the state of single days.
use std::collections::BTreeMap;

use super::super::{FIXED, MONTHLY, Month, Terms};
use laravel::time::ToSpan;
use laravel::time::civil::Date;

pub struct Fee {
    pub client: Option<i64>,
    pub total: i64,
    /// The last version of its price.
    pub newest: i32,
    /// The first day without it; `None` while it is in force.
    pub ended: Option<Date>,
}

/// The last agreement until this day that took the place of the others, and what was added to it after.
fn state(terms: &[Terms], day: Date) -> Vec<&Terms> {
    let begun: Vec<&Terms> = terms.iter().filter(|terms| terms.effective_on <= day).collect();
    let base = begun.iter().rposition(|terms| terms.adds != Some(true));
    begun[base.unwrap_or(0)..].to_vec()
}

fn day_before(day: Date) -> Date {
    day.checked_sub(1.day()).expect("day")
}

/// The days around each change.
fn days(terms: &[Terms]) -> Vec<Date> {
    let around = terms
        .iter()
        .flat_map(|terms| [day_before(terms.effective_on), terms.effective_on]);
    let mut days: Vec<Date> = around.collect();
    days.sort_unstable();
    days
}

/// The first version of the fixed fee of each fixed version.
pub fn owners(terms: &[Terms]) -> BTreeMap<i32, i32> {
    let mut owners = BTreeMap::<i32, i32>::new();
    for (index, new) in terms.iter().enumerate().filter(|(_, terms)| terms.fee_kind == FIXED) {
        let from = new.effective_on;
        let in_force = |terms: &[Terms], day: Date, old: &Terms| {
            state(terms, day).iter().any(|terms| terms.version == old.version)
        };
        let far = from.max(*days(terms).last().expect("day"));
        let mut same: Vec<i32> = Vec::new();
        for old in terms[..index]
            .iter()
            .filter(|old| old.fee_kind == FIXED && old.client_id == new.client_id)
        {
            let own = owners[&old.version];
            let first = terms.iter().filter(|terms| owners.get(&terms.version) == Some(&own));
            let begins = first.map(|terms| terms.effective_on).min().expect("day");
            let later = days(&terms[..index])
                .into_iter()
                .chain([from])
                .filter(|day| *day >= from);
            let replaced = begins >= from
                || in_force(&terms[..=index], day_before(from), old)
                || later.into_iter().any(|day| in_force(&terms[..index], day, old));
            let goes_on = if new.adds == Some(true) {
                in_force(&terms[..index], far, old)
            } else {
                replaced
            };
            same.extend(goes_on.then_some(own));
        }
        let own = same.iter().copied().min().unwrap_or(new.version);
        for fee in owners.values_mut().filter(|fee| same.contains(fee)) {
            *fee = own;
        }
        owners.insert(new.version, own);
    }
    owners
}

/// Before the first agreement begins, it counts already.
pub fn first_day(terms: &[Terms], today: Date) -> Date {
    let begins = terms.iter().map(|terms| terms.effective_on).min();
    begins.map_or(today, |begins| begins.max(today))
}

/// The fixed fees that had begun, by their first version.
pub fn fees(terms: &[Terms], today: Date) -> BTreeMap<i32, Fee> {
    let owners = owners(terms);
    let today = first_day(terms, today);
    let mut fees = BTreeMap::new();
    let past = days(terms).into_iter().filter(|day| *day < today);
    for day in past.chain([today]) {
        let mut prices = BTreeMap::<i32, (i64, i32)>::new();
        for terms in state(terms, day) {
            if let Some(own) = owners.get(&terms.version) {
                let (total, newest) = prices.entry(*own).or_default();
                *total += terms.amount_cents;
                *newest = terms.version;
            }
        }
        for (own, fee) in &mut fees {
            let fee: &mut Fee = fee;
            if !prices.contains_key(own) && fee.ended.is_none() {
                fee.ended = Some(day);
            }
        }
        for (own, (total, newest)) in prices {
            let client = terms
                .iter()
                .find(|terms| terms.version == own)
                .and_then(|terms| terms.client_id);
            fees.insert(
                own,
                Fee {
                    client,
                    total,
                    newest,
                    ended: None,
                },
            );
        }
    }
    fees
}

/// Another agreement took the place of a version of this fee from its first day or before.
pub fn is_void(terms: &[Terms], stored: i32, today: Date) -> bool {
    let owners = owners(terms);
    let today = first_day(terms, today);
    let mut own = terms
        .iter()
        .filter(|terms| owners.get(&terms.version) == owners.get(&stored));
    own.any(|own| {
        let mut later = terms
            .iter()
            .filter(|terms| terms.version > own.version && terms.adds != Some(true));
        later.any(|later| later.effective_on <= own.effective_on.min(today))
    })
}

/// The price of a month, and its newest agreement.
pub fn month(terms: &[Terms], month: Month) -> Option<(i64, &Terms)> {
    let mut state_then = state(terms, month.first_day());
    if state_then.is_empty() {
        state_then = state(terms, month.last_day());
    }
    let mut monthly = state_then.iter().filter(|terms| terms.fee_kind == MONTHLY);
    let price = monthly.clone().map(|terms| terms.amount_cents).sum();
    monthly.next_back().map(|terms| (price, *terms))
}
