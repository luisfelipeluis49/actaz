//! Splits an agreed fee into the service value, CBS and IBS of a national note (#459, ADR 0086).
//!
//! The owner decided on 2026-12-23 that the agreed fee already includes CBS and IBS. The note states them outside
//! `vServ`, so ActaZ looks for the `vServ` whose total is the fee. The arithmetic is the one of the official
//! calculator (its ADR003): an effective rate has 4 decimals, each amount is rounded once to the cent, half to even,
//! and the state and city parts of IBS are rounded apart.

use super::tax_rates::YearRates;

/// What decides the taxes of one fee.
#[derive(Clone, Copy, Debug)]
pub struct SplitRules<'a> {
    pub rates: &'a YearRates,
    /// Rate of the city, in basis points. `None` when the firm pays a fixed ISS: the note then has no ISS amount
    /// (E1307), so none leaves the base.
    pub iss_rate_bps: Option<i32>,
    /// `3_000` for the 30% reduction of regulated professions (LC 214/2025, art. 127), or `0`.
    pub reduction_bps: i64,
    /// `tpEnteGov` when the client is a public-law body.
    pub public_level: Option<&'a str>,
}

impl SplitRules<'_> {
    /// CBS and IBS on the service value less ISS, in parts per million.
    pub fn rates_ppm(&self) -> (i64, i64) {
        let (cbs, state, city) = effective_rates(self);
        (cbs, state + city)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeSplit {
    pub fee_cents: i64,
    /// `vServ`.
    pub service_cents: i64,
    /// ISS on the service value. The national system calculates it with the city's own rate.
    pub iss_cents: i64,
    pub iss_rate_bps: Option<i32>,
    pub cbs_cents: i64,
    pub ibs_state_cents: i64,
    pub ibs_city_cents: i64,
}

impl FeeSplit {
    /// `vIBSTot`.
    pub const fn ibs_cents(&self) -> i64 {
        self.ibs_state_cents + self.ibs_city_cents
    }

    pub const fn total_cents(&self) -> i64 {
        self.service_cents + self.cbs_cents + self.ibs_cents()
    }

    /// Cents of the fee that no service value can reach. Never negative.
    pub const fn shortfall_cents(&self) -> i64 {
        self.fee_cents - self.total_cents()
    }
}

/// The largest service value whose total is not above the fee. A higher service value always has a higher total, so
/// a binary search finds it. The layout has no field for a leftover cent: a conditional discount depends on a later
/// event and stays in the base (LC 214/2025, art. 12), and an unconditional one only moves `vServ`.
pub fn split_fee(fee_cents: i64, rules: &SplitRules<'_>) -> FeeSplit {
    let (mut low, mut high) = (0, fee_cents.max(0));
    while low < high {
        let middle = low + (high - low + 1) / 2;
        if taxed(fee_cents, middle, rules).total_cents() <= fee_cents {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    taxed(fee_cents, low, rules)
}

fn taxed(fee_cents: i64, service_cents: i64, rules: &SplitRules<'_>) -> FeeSplit {
    let iss_cents = share(service_cents, i64::from(rules.iss_rate_bps.unwrap_or(0)), 10_000);
    let base = service_cents - iss_cents;
    let (cbs, state, city) = effective_rates(rules);
    FeeSplit {
        fee_cents,
        service_cents,
        iss_cents,
        iss_rate_bps: rules.iss_rate_bps,
        cbs_cents: share(base, cbs, 1_000_000),
        ibs_state_cents: share(base, state, 1_000_000),
        ibs_city_cents: share(base, city, 1_000_000),
    }
}

/// CBS, state IBS and city IBS as the note applies them. In a sale to a public-law body the reducer applies, and the
/// buyer's government keeps the whole IBS; the Union also keeps CBS, which moves to nobody else before 2029
/// (LC 214/2025, arts. 372, 472 and 473).
// TODO(legal): the Senate Resolution fixes the 2027 reducer for the CBS rates, while the layout and the official
// calculator apply it to IBS as well. ActaZ follows them, because they calculate the note.
fn effective_rates(rules: &SplitRules<'_>) -> (i64, i64, i64) {
    let reducer = rules.public_level.map_or(0, |_| rules.rates.public_reducer_bps);
    let kept = (10_000 - rules.reduction_bps) * (10_000 - reducer);
    let effective = |rate: i64| share(rate, kept, 100_000_000);
    let (cbs, state, city) = (
        effective(rules.rates.cbs),
        effective(rules.rates.ibs_state),
        effective(rules.rates.ibs_city),
    );
    match rules.public_level {
        None => (cbs, state, city),
        Some("1") => (cbs + state + city, 0, 0),
        Some("4") => (cbs, 0, state + city),
        Some(_) => (cbs, state + city, 0),
    }
}

/// `value * part / whole`, rounded half to even (ABNT NBR 5891).
fn share(value: i64, part: i64, whole: i64) -> i64 {
    let (product, whole) = (i128::from(value) * i128::from(part), i128::from(whole));
    let (quotient, twice_rest) = (product / whole, product % whole * 2);
    let up = twice_rest > whole || (twice_rest == whole && quotient % 2 == 1);
    (quotient + i128::from(up)) as i64
}
