//! What the agreements of a history come to, worked out another way than the code: from the state of single days.
use std::collections::{BTreeMap, BTreeSet};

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

/// The versions that a version did away with: those it names, and all that these had done away with.
fn gone(terms: &[Terms], new: &Terms) -> BTreeSet<i32> {
    let older = terms.iter().filter(|old| old.version < new.version);
    let named = |old: &&Terms| match &new.replaced {
        Some(versions) => versions.contains(&old.version),
        None => new.adds != Some(true),
    };
    let named: Vec<&Terms> = older.filter(named).collect();
    let mut all: BTreeSet<i32> = named.iter().flat_map(|old| gone(terms, old)).collect();
    all.extend(named.iter().map(|old| old.version));
    all
}

/// Reads the agreements that began until this day one after the other, as a person would on that day.
fn state(terms: &[Terms], day: Date) -> Vec<&Terms> {
    let mut state = Vec::<&Terms>::new();
    for new in terms.iter().filter(|terms| terms.effective_on <= day) {
        let gone = gone(terms, new);
        state.retain(|old| !gone.contains(&old.version));
        state.push(new);
    }
    state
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
            let replaced = replaced && gone(terms, new).contains(&old.version);
            let goes_on = replaced || in_force(&terms[..index], far, old);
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
        let mut later = terms.iter().filter(|later| gone(terms, later).contains(&own.version));
        later.any(|later| later.effective_on <= own.effective_on.min(today))
    })
}

/// The price of a month, and its newest agreement. All of it was agreed by one client.
pub fn month(terms: &[Terms], month: Month) -> Option<(i64, &Terms)> {
    let mut state_then = state(terms, month.first_day());
    if state_then.is_empty() {
        state_then = state(terms, month.last_day());
    }
    let mut monthly = state_then.iter().filter(|terms| terms.fee_kind == MONTHLY);
    let price = monthly.clone().map(|terms| terms.amount_cents).sum();
    let clients: BTreeSet<_> = monthly.clone().map(|terms| terms.client_id).collect();
    assert!(clients.len() < 2, "{month:?} is owed by two clients: {terms:?}");
    monthly.next_back().map(|terms| (price, *terms))
}
