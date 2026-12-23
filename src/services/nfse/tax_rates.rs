//! CBS and IBS rates of each year, with the act that fixed them (#459, ADR 0086).
//!
//! A year is here only when its rates are law. Every other year refuses the note, so nothing is guessed.

/// Rates in ten-thousandths of a percent (`104_000` is 10.4%), the precision of the official calculator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YearRates {
    year: &'static str,
    pub cbs: i64,
    pub ibs_state: i64,
    pub ibs_city: i64,
    /// Share taken off the rates in a sale to a public-law body, in basis points.
    pub public_reducer_bps: i64,
}

const YEARS: [YearRates; 1] = [
    // CBS: 10.5% (Senate Resolution 61/2026, art. 1) less 0.1 point (LC 214/2025, art. 347).
    // IBS: 0.05% for the state and 0.05% for the city (LC 214/2025, art. 344).
    // Public purchases: reducer of 39.7% (Senate Resolution 61/2026, art. 2).
    YearRates {
        year: "2027",
        cbs: 104_000,
        ibs_state: 500,
        ibs_city: 500,
        public_reducer_bps: 3_970,
    },
];

/// The rates of the year of `date` (`YYYY-MM-DD`).
pub fn rates_on(date: &str) -> Option<&'static YearRates> {
    let year = date.get(..4)?;
    YEARS.iter().find(|rates| rates.year == year)
}
