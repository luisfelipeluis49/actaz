//! Which fixed fees the versions of an agreement come to (#519, ADR 0099). A corrected price, whatever its date, is the
//! same fee: what was billed of it counts. Another client, or a fee that ended before, makes a fee of its own.
use std::collections::BTreeMap;

use laravel::time::civil::Date;

use super::terms::{FIXED, Period, Terms, periods, same_client, takeovers};

/// One fixed fee of a case on a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedFee {
    /// The version with which it began.
    pub version: i32,
    /// Who agreed it; `None` for the client of the case.
    pub client_id: Option<i64>,
    pub total_cents: i64,
    /// The last version that its price comes from.
    pub newest_version: i32,
    /// False for one that was replaced from its beginning: a mistake, or an agreement that never came to be.
    pub was_in_force: bool,
    pub standing: Standing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Two can be in force at once, when another client adds a fee.
    InForce,
    /// Something else took its place on this day, which can be before it began.
    Ended(Date),
    /// It begins later.
    Waiting,
}

/// A fee while the versions are read, over all days.
struct Track {
    version: i32,
    client_id: Option<i64>,
    begins: Date,
}

/// A fixed version that is read, and what the ones before it came to.
struct Reading<'a> {
    terms: &'a Terms,
    before: Vec<Period<'a>>,
    /// Which of them it takes the place of.
    takes: &'a [bool],
}

/// The fixed fees of a case, and to which of them each version belongs.
#[derive(Debug, Default)]
pub struct FixedFees {
    pub fees: Vec<FixedFee>,
    fee_of: BTreeMap<i32, i32>,
}

impl FixedFees {
    /// `terms` by version; `day` as [`super::terms::in_force`] takes it.
    pub fn on(terms: &[Terms], day: Date) -> Self {
        let mut found = Self::default();
        let periods = periods(terms);
        for track in found.read(terms) {
            let own = |period: &&Period<'_>| found.fee_of.get(&period.terms.version) == Some(&track.version);
            let own: Vec<Period<'_>> = periods.iter().filter(own).copied().collect();
            let begun = own.iter().filter(|period| period.has_begun(day));
            let newest = begun.map(|period| period.terms.version).max();
            let (total_cents, standing) = standing(&own, day);
            found.fees.push(FixedFee {
                version: track.version,
                client_id: track.client_id,
                total_cents,
                newest_version: newest.unwrap_or(track.version),
                was_in_force: newest.is_some(),
                standing,
            });
        }
        found
    }

    /// Only to which fee each version belongs.
    pub fn by_version(terms: &[Terms]) -> Self {
        let mut found = Self::default();
        found.read(terms);
        found
    }

    /// The fee of an instalment or an amount that was written down with this version.
    pub fn version_of(&self, stored: i32) -> i32 {
        self.fee_of.get(&stored).copied().unwrap_or(stored)
    }

    pub fn find(&self, version: i32) -> Option<&FixedFee> {
        self.fees.iter().find(|fee| fee.version == version)
    }

    /// Gives each version its fee. This does not depend on the day, so an instalment never changes its fee by itself.
    fn read(&mut self, terms: &[Terms]) -> Vec<Track> {
        let mut tracks: Vec<Track> = Vec::new();
        let taken = takeovers(terms);
        for (index, version) in terms.iter().enumerate().filter(|(_, terms)| terms.fee_kind == FIXED) {
            let reading = Reading {
                terms: version,
                before: periods(&terms[..index]),
                takes: &taken[index],
            };
            let own = self.take(&mut tracks, &reading);
            tracks.push(own);
            tracks.sort_by_key(|track| track.version);
        }
        tracks
    }

    /// A fee without an end takes any price of the same client: one that adds, one in its place, and one that takes the
    /// place of something else. A fee that ended goes on only with a price in its place that still finds it, or that
    /// replaces it from its beginning.
    fn goes_on(&self, track: &Track, reading: &Reading<'_>) -> bool {
        let own = |period: &Period<'_>| self.fee_of.get(&period.terms.version) == Some(&track.version);
        let ends: Vec<Option<Date>> = reading
            .before
            .iter()
            .filter(|period| own(period))
            .map(|own| own.end)
            .collect();
        let still_found = || {
            let mut taken = reading.before.iter().zip(reading.takes);
            let end = ends
                .iter()
                .flatten()
                .max()
                .is_some_and(|end| *end.max(&track.begins) >= reading.terms.effective_on);
            end && taken.any(|(period, taken)| *taken && own(period))
        };
        same_client(track.client_id, reading.terms.client_id) && (ends.contains(&None) || still_found())
    }

    /// The fees that this version goes on with, as one. Without a client it goes on with the last one only.
    fn take(&mut self, tracks: &mut Vec<Track>, reading: &Reading<'_>) -> Track {
        let terms = reading.terms;
        let last = tracks.iter().rposition(|track| self.goes_on(track, reading));
        let mut same = Vec::new();
        for (index, track) in std::mem::take(tracks).into_iter().enumerate() {
            let goes_on = self.goes_on(&track, reading) && (terms.client_id.is_some() || Some(index) == last);
            if goes_on { &mut same } else { &mut *tracks }.push(track);
        }
        let version = same.first().map_or(terms.version, |track| track.version);
        for fee in self.fee_of.values_mut() {
            if same.iter().any(|track| track.version == *fee) {
                *fee = version;
            }
        }
        self.fee_of.insert(terms.version, version);
        let known = same.iter().find_map(|track| track.client_id);
        let begins = same.iter().map(|track| track.begins).min();
        Track {
            version,
            client_id: terms.client_id.or(known),
            begins: begins.map_or(terms.effective_on, |begins| begins.min(terms.effective_on)),
        }
    }
}

fn price<'a>(periods: impl Iterator<Item = &'a Period<'a>>) -> i64 {
    periods.map(|period| period.terms.amount_cents).sum()
}

/// The price of a fee on the day, or its last one, from the periods of its own versions.
fn standing(own: &[Period<'_>], day: Date) -> (i64, Standing) {
    if own.iter().any(|period| period.covers(day)) {
        return (price(own.iter().filter(|period| period.covers(day))), Standing::InForce);
    }
    let begun = || own.iter().filter(|period| period.has_begun(day));
    if let Some(end) = begun().filter_map(|period| period.end).max() {
        return (
            price(begun().filter(|period| period.end == Some(end))),
            Standing::Ended(end),
        );
    }
    // A version that was replaced before it began was never in force, and its instalments may be planned or billed.
    let mut void = own
        .iter()
        .filter(|period| period.is_void())
        .filter_map(|period| period.end);
    let standing = void.find(|end| *end <= day).map_or(Standing::Waiting, Standing::Ended);
    (whole_price(own), standing)
}

/// Of all versions of the fee, whatever their day.
fn whole_price(own: &[Period<'_>]) -> i64 {
    let own: Vec<Terms> = own.iter().map(|period| period.terms.clone()).collect();
    let last = periods(&own);
    price(last.iter().filter(|period| period.end.is_none()))
}
