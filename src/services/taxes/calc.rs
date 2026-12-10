//! Pure tax arithmetic for the taxes module (#72, ADR 0072). Everything is integer: money in cents, rates in basis
//! points (1 bp = 0.01 %) or parts per million (ppm = 0.0001 %), intermediate products in `i128`. Every tribute is
//! rounded half-up to the cent exactly once, from the unrounded product. No LLM, no floating point.
//!
//! These are ESTIMATES for the firm's own planning, not filings. `TODO(legal)` marks the points waiting on the #81
//! round; until answered the earlier-date / higher-estimate reading is used.

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};

/// Bumped whenever a rate table or rounding rule here changes (ADR 0072).
pub const RULE_VERSION: &str = "2026-12-09.1";

/// Annual revenue ceiling of the Simples Nacional (LC 123/2006 art. 3 II), in cents.
pub const SIMPLES_LIMIT_CENTS: i64 = 480_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bracket {
    /// Upper bound of RBT12 (inclusive) for this bracket, in cents.
    pub up_to_cents: i64,
    /// Nominal rate in ppm (4.5 % = 45 000).
    pub nominal_ppm: i64,
    pub deduction_cents: i64,
}

const fn b(up_to_cents: i64, nominal_ppm: i64, deduction_cents: i64) -> Bracket {
    Bracket {
        up_to_cents,
        nominal_ppm,
        deduction_cents,
    }
}

// TODO(legal): tables from LC 123/2006 Anexos III, IV and V (as amended by LC 155/2016), confirmed in the #81 round.
pub const ANNEX_III: [Bracket; 6] = [
    b(18_000_000, 60_000, 0),
    b(36_000_000, 112_000, 936_000),
    b(72_000_000, 135_000, 1_764_000),
    b(180_000_000, 160_000, 3_564_000),
    b(360_000_000, 210_000, 12_564_000),
    b(480_000_000, 330_000, 64_800_000),
];
/// Advocacia: Anexo IV (art. 18 §5º-C IV). The employer's social-security contribution (CPP) is NOT in the DAS.
pub const ANNEX_IV: [Bracket; 6] = [
    b(18_000_000, 45_000, 0),
    b(36_000_000, 90_000, 810_000),
    b(72_000_000, 102_000, 1_242_000),
    b(180_000_000, 140_000, 3_978_000),
    b(360_000_000, 220_000, 18_378_000),
    b(480_000_000, 330_000, 82_800_000),
];
pub const ANNEX_V: [Bracket; 6] = [
    b(18_000_000, 155_000, 0),
    b(36_000_000, 180_000, 450_000),
    b(72_000_000, 195_000, 990_000),
    b(180_000_000, 205_000, 1_710_000),
    b(360_000_000, 230_000, 6_210_000),
    b(480_000_000, 305_000, 54_000_000),
];

pub fn annex_table(annex: &str) -> Option<&'static [Bracket; 6]> {
    match annex {
        "III" => Some(&ANNEX_III),
        "IV" => Some(&ANNEX_IV),
        "V" => Some(&ANNEX_V),
        _ => None,
    }
}

/// `numerator / denominator`, rounded half-up. Both are non-negative here; a negative numerator yields 0.
pub fn round_div(numerator: i128, denominator: i128) -> i64 {
    if numerator <= 0 || denominator <= 0 {
        return 0;
    }
    i64::try_from((numerator * 2 + denominator) / (denominator * 2)).unwrap_or(i64::MAX)
}

/// `amount × bps / 10 000`, rounded half-up to the cent.
pub fn bps_of(amount_cents: i64, bps: i32) -> i64 {
    round_div(i128::from(amount_cents) * i128::from(bps), 10_000)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimplesResult {
    /// 1-based bracket (faixa) of the RBT12.
    pub bracket: usize,
    pub nominal_ppm: i64,
    pub deduction_cents: i64,
    /// `(RBT12 × nominal − deduction) / RBT12`, in ppm, rounded for display only. The DAS does not use it.
    pub effective_ppm: i64,
    pub das_cents: i64,
    /// RBT12 above the Simples ceiling: the firm is outside the regime, the estimate uses the last bracket.
    pub above_limit: bool,
}

/// DAS of the month: `revenue × (RBT12 × nominal − deduction) / RBT12`, in one expression, rounded once
/// (LC 123/2006 art. 18 §1º; Resolução CGSN 140/2018 art. 25). An RBT12 of zero uses the first bracket's nominal rate.
pub fn simples_das(annex: &str, rbt12_cents: i64, revenue_cents: i64) -> Option<SimplesResult> {
    let table = annex_table(annex)?;
    let rbt12 = rbt12_cents.max(0);
    let index = table
        .iter()
        .position(|bracket| rbt12 <= bracket.up_to_cents)
        .unwrap_or(table.len() - 1);
    let bracket = table[index];
    let revenue = i128::from(revenue_cents.max(0));
    let (effective_ppm, das_cents) = if rbt12 == 0 {
        (
            bracket.nominal_ppm,
            round_div(revenue * i128::from(bracket.nominal_ppm), 1_000_000),
        )
    } else {
        let rbt = i128::from(rbt12);
        let net = rbt * i128::from(bracket.nominal_ppm) - i128::from(bracket.deduction_cents) * 1_000_000;
        (round_div(net, rbt), round_div(revenue * net, rbt * 1_000_000))
    };
    Some(SimplesResult {
        bracket: index + 1,
        nominal_ppm: bracket.nominal_ppm,
        deduction_cents: bracket.deduction_cents,
        effective_ppm,
        das_cents,
        above_limit: rbt12 > SIMPLES_LIMIT_CENTS,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresumidoRates {
    pub presumption_bps: i32,
    pub irpj_bps: i32,
    pub irpj_additional_bps: i32,
    pub irpj_additional_threshold_cents: i64,
    pub csll_bps: i32,
    pub pis_bps: i32,
    pub cofins_bps: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresumidoResult {
    /// Revenue × presumption (32 % for legal services), the base of IRPJ and CSLL.
    pub base_cents: i64,
    pub irpj_cents: i64,
    pub irpj_additional_cents: i64,
    pub csll_cents: i64,
    pub pis_cents: i64,
    pub cofins_cents: i64,
}

/// Lucro Presumido on the month's revenue. TODO(legal): IRPJ and CSLL are assessed per quarter (Lei 9.430/1996 art. 1º);
/// the monthly estimate applies the additional over `R$ 20.000` per month, which equals the quarterly `R$ 60.000` only
/// when revenue is even across the quarter.
pub fn presumido(revenue_cents: i64, rates: &PresumidoRates) -> PresumidoResult {
    let revenue = revenue_cents.max(0);
    let base = bps_of(revenue, rates.presumption_bps);
    PresumidoResult {
        base_cents: base,
        irpj_cents: bps_of(base, rates.irpj_bps),
        irpj_additional_cents: bps_of(
            (base - rates.irpj_additional_threshold_cents).max(0),
            rates.irpj_additional_bps,
        ),
        csll_cents: bps_of(base, rates.csll_bps),
        pis_cents: bps_of(revenue, rates.pis_bps),
        cofins_cents: bps_of(revenue, rates.cofins_bps),
    }
}

/// ISS of the month: a rate over the revenue, or a fixed amount per professional (sociedade uniprofissional,
/// Decreto-Lei 406/1968 art. 9º §§1º-3º). TODO(legal): the fixed regime is not available inside the Simples Nacional.
pub fn iss(
    revenue_cents: i64,
    mode: &str,
    rate_bps: i32,
    fixed_per_professional_cents: i64,
    professionals: i32,
) -> i64 {
    if mode == "fixo_profissional" {
        fixed_per_professional_cents
            .saturating_mul(i64::from(professionals.max(0)))
            .max(0)
    } else {
        bps_of(revenue_cents.max(0), rate_bps)
    }
}

/// Splits the CSRF withheld (4.65 %) into its three contributions: CSLL 1 %, PIS 0.65 %, COFINS 3 % (Lei 10.833/2003
/// art. 30). CSLL and PIS are rounded half-up; COFINS takes the remainder, so the parts always add up to the total.
pub fn split_csrf(csrf_cents: i64) -> (i64, i64, i64) {
    let total = csrf_cents.max(0);
    let csll = round_div(i128::from(total) * 100, 465).min(total);
    let pis = round_div(i128::from(total) * 65, 465).min(total - csll);
    (csll, pis, total - csll - pis)
}

/// Due date of a tribute for `period_month` (the first day of the month): `due_day` of the next month, clamped to the
/// last day of that month. A Saturday or Sunday moves EARLIER to the Friday (anticipation, Lei 9.430/1996 art. 5º §1º).
/// TODO(legal): national and municipal holidays are not known here, so a due date can still fall on one.
pub fn due_date(period_month: Date, due_day: i16) -> Option<Date> {
    let next = Date::new(period_month.year(), period_month.month(), 1)
        .ok()?
        .checked_add(1.month())
        .ok()?;
    let day = i8::try_from(due_day).ok()?.clamp(1, next.days_in_month());
    let date = Date::new(next.year(), next.month(), day).ok()?;
    let shifted = match date.weekday() {
        Weekday::Saturday => date.checked_sub(1.day()).ok()?,
        Weekday::Sunday => date.checked_sub(2.days()).ok()?,
        _ => date,
    };
    Some(shifted)
}
