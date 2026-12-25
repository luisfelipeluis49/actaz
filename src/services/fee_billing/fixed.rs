//! Which fixed fees the versions of an agreement come to (#519, ADR 0099). A corrected price, whatever its date, is the
//! same fee: what was billed of it counts. Another client, or a fee that ended before, makes a fee of its own.
use std::collections::BTreeMap;

use laravel::time::civil::Date;

use super::terms::{FIXED, Terms, begun};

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
    ends: Option<Date>,
}

impl Track {
    /// A price in the place of others goes on with the fee that it still finds, or that it replaces from its beginning.
    /// One that adds needs a fee that has no end.
    fn goes_on_with(&self, terms: &Terms) -> bool {
        let found = |end: Date| !terms.adds_up() && end.max(self.begins) >= terms.effective_on;
        same_client(self.client_id, terms.client_id) && self.ends.is_none_or(found)
    }

    fn end(&mut self, on: Date) {
        self.ends = Some(self.ends.map_or(on, |end| end.min(on)));
    }
}

/// Nobody named on one of the sides is no other client.
fn same_client(one: Option<i64>, other: Option<i64>) -> bool {
    one.zip(other).is_none_or(|(one, other)| one == other)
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
        let tracks = found.read(terms);
        let (in_force, mut ended) = found.standing(terms, day);
        let had_force: Vec<i32> = in_force.keys().chain(ended.keys()).copied().collect();
        found.end_overtaken(terms, day, &in_force, &mut ended);
        for track in tracks {
            let version = track.version;
            let (price, standing) = match (in_force.get(&version), ended.get(&version)) {
                (Some(price), _) => (*price, Standing::InForce),
                (None, Some((on, price))) => (*price, Standing::Ended(*on)),
                (None, None) => (found.whole_price(terms, version), Standing::Waiting),
            };
            found.fees.push(FixedFee {
                version,
                client_id: track.client_id,
                total_cents: price,
                newest_version: found.newest(terms, day, version),
                was_in_force: had_force.contains(&version),
                standing,
            });
        }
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
        for version in terms {
            let own = (version.fee_kind == FIXED).then(|| self.take(&mut tracks, version));
            if !version.adds_up() {
                tracks.iter_mut().for_each(|track| track.end(version.effective_on));
            }
            tracks.extend(own);
            tracks.sort_by_key(|track| track.version);
        }
        tracks
    }

    /// The fees that this version goes on with, as one. Without a client it goes on with the last one only.
    fn take(&mut self, tracks: &mut Vec<Track>, terms: &Terms) -> Track {
        let last = tracks.iter().rposition(|track| track.goes_on_with(terms));
        let mut same = Vec::new();
        for (index, track) in std::mem::take(tracks).into_iter().enumerate() {
            let goes_on = track.goes_on_with(terms) && (terms.client_id.is_some() || Some(index) == last);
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
            ends: None,
        }
    }

    /// The fees in force on the day, and those that were and are not any more.
    fn standing(&self, terms: &[Terms], day: Date) -> (BTreeMap<i32, i64>, BTreeMap<i32, (Date, i64)>) {
        let (mut in_force, mut ended) = (BTreeMap::new(), BTreeMap::new());
        for version in begun(terms, day) {
            let own = (version.fee_kind == FIXED).then(|| self.version_of(version.version));
            if !version.adds_up() {
                let gone = std::mem::take(&mut in_force);
                ended.extend(
                    gone.into_iter()
                        .map(|(fee, price)| (fee, (version.effective_on, price))),
                );
            }
            if let Some(own) = own {
                ended.remove(&own);
                *in_force.entry(own).or_insert(0) += version.amount_cents;
            }
        }
        (in_force, ended)
    }

    /// A version that was replaced before it began was never in force, and its instalments may be planned or billed.
    fn end_overtaken(
        &self,
        terms: &[Terms],
        day: Date,
        in_force: &BTreeMap<i32, i64>,
        ended: &mut BTreeMap<i32, (Date, i64)>,
    ) {
        for own in terms.iter().filter(|own| own.fee_kind == FIXED) {
            let fee = self.version_of(own.version);
            let over = terms
                .iter()
                .filter(|later| later.overtakes(own))
                .map(|later| later.effective_on);
            let Some(on) = over.min().filter(|on| *on <= day) else {
                continue;
            };
            if !in_force.contains_key(&fee) && !ended.contains_key(&fee) {
                ended.insert(fee, (on, self.whole_price(terms, fee)));
            }
        }
    }

    /// The last version of the fee that had begun on the day.
    fn newest(&self, terms: &[Terms], day: Date, fee: i32) -> i32 {
        let own = begun(terms, day).map(|terms| terms.version);
        let own = own.filter(|version| self.fee_of.get(version) == Some(&fee));
        own.max().unwrap_or(fee)
    }

    /// Of all versions of the fee, whatever their day.
    fn whole_price(&self, terms: &[Terms], fee: i32) -> i64 {
        let own = terms.iter().filter(|own| self.fee_of.get(&own.version) == Some(&fee));
        own.fold(0, |price, own| if own.adds_up() { price } else { 0 } + own.amount_cents)
    }
}
