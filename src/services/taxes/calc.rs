//! Pure tax arithmetic for the taxes module (#72, ADR 0072). Everything is integer: money in cents, rates in basis
//! points (1 bp = 0.01 %) or parts per million (ppm = 0.0001 %), intermediate products in `i128`. Every tribute is
//! rounded half-up to the cent exactly once, from the unrounded product. No LLM, no floating point.
//!
//! These are ESTIMATES for the firm's own planning, not filings. `TODO(legal)` marks the points waiting on the #81
//! round; until answered the earlier-date / higher-estimate reading is used.

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};
use serde::{Deserialize, Serialize};

use super::cents_str;

/// Bumped whenever a rate table or rounding rule here changes (ADR 0072).
pub const RULE_VERSION: &str = "2026-12-25.2";

/// Annual revenue up to which the DAS also collects ISS and IBS (LC 123/2006 art. 13-A), in cents.
pub const SIMPLES_SUBLIMIT_CENTS: i64 = 360_000_000;
/// The share of a quarter in the R$ 5.000.000,00 a year above which the presumption of profit rises (LC 224/2025,
/// art. 4º §5º; IN RFB 2.305/2025, art. 15 §2º), in cents.
pub const PRESUMPTION_LIMIT_CENTS: i64 = 125_000_000;
/// From this day the increase is 20% for IRPJ, and 10% before (LC 239/2026, art. 15, II).
const IRPJ_INCREASE_20_FROM: Date = Date::constant(2027, 1, 1);
/// From this day the increase is 20% for CSLL, which waits 90 days, and 10% before (LC 239/2026, art. 15, I).
const CSLL_INCREASE_20_FROM: Date = Date::constant(2027, 3, 1);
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

/// First year whose annex tables are not here.
pub const SIMPLES_TABLES_END: i16 = 2029;

// Tables of 2027 and 2028: Resolução CGSN 196/2026, Anexos III and IV, and Resolução CGSN 199/2026, art. 3º, Anexo V
// (LC 214/2025, Anexos XX to XXII). Only the nominal rate of the last bracket differs from 2026.
pub const ANNEX_III: [Bracket; 6] = [
    b(18_000_000, 60_000, 0),
    b(36_000_000, 112_000, 936_000),
    b(72_000_000, 135_000, 1_764_000),
    b(180_000_000, 160_000, 3_564_000),
    b(360_000_000, 210_000, 12_564_000),
    b(480_000_000, 329_000, 64_800_000),
];
/// Advocacia: Anexo IV (art. 18 §5º-C IV). The employer's social-security contribution (CPP) is NOT in the DAS.
pub const ANNEX_IV: [Bracket; 6] = [
    b(18_000_000, 45_000, 0),
    b(36_000_000, 90_000, 810_000),
    b(72_000_000, 102_000, 1_242_000),
    b(180_000_000, 140_000, 3_978_000),
    b(360_000_000, 220_000, 18_378_000),
    b(480_000_000, 329_000, 82_800_000),
];
pub const ANNEX_V: [Bracket; 6] = [
    b(18_000_000, 155_000, 0),
    b(36_000_000, 180_000, 450_000),
    b(72_000_000, 195_000, 990_000),
    b(180_000_000, 205_000, 1_710_000),
    b(360_000_000, 230_000, 6_210_000),
    b(480_000_000, 304_000, 54_000_000),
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresumidoResult {
    /// Revenue × presumption (32 % for legal services), raised for the part above the limit.
    pub irpj_base_cents: i64,
    /// Like the base of IRPJ, but with the increase of the CSLL, which may differ.
    pub csll_base_cents: i64,
    pub irpj_cents: i64,
    pub irpj_additional_cents: i64,
    pub csll_cents: i64,
}

/// The part of a month's revenue that is above the limit, and by how much each presumption rises on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresumptionIncrease {
    #[serde(with = "cents_str")]
    pub excess_cents: i64,
    pub irpj_percent: i64,
    pub csll_percent: i64,
}

impl PresumptionIncrease {
    /// The increase of the month that holds `day`, on `excess_cents` of its revenue.
    pub fn on(day: Date, excess_cents: i64) -> Self {
        Self {
            excess_cents,
            irpj_percent: if day < IRPJ_INCREASE_20_FROM { 10 } else { 20 },
            csll_percent: if day < CSLL_INCREASE_20_FROM { 10 } else { 20 },
        }
    }
}

/// One earlier quarter of the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quarter {
    pub revenue_cents: i64,
    /// ActaZ has revenue from before the quarter started, so what the quarter did not use of the limit is real.
    pub known: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuarterLimit {
    /// Limit of the current quarter: its share and what the earlier quarters left unused.
    pub limit_cents: i64,
    /// Revenue of the earlier quarters that was above their limits.
    pub earlier_excess_cents: i64,
}

/// The limit of the quarter after the `earlier` ones of the same year. The unused part of a limit goes to the next
/// quarter (IN RFB 2.305/2025, art. 15 §§ 2º-4º). This also gives the limit of §5º III in the last quarter.
pub fn quarter_limit(earlier: &[Quarter]) -> QuarterLimit {
    let first = QuarterLimit {
        limit_cents: PRESUMPTION_LIMIT_CENTS,
        earlier_excess_cents: 0,
    };
    earlier.iter().fold(first, |standing, quarter| {
        let revenue = quarter.revenue_cents.max(0);
        let unused = if quarter.known {
            (standing.limit_cents - revenue).max(0)
        } else {
            0
        };
        QuarterLimit {
            limit_cents: PRESUMPTION_LIMIT_CENTS + unused,
            earlier_excess_cents: standing.earlier_excess_cents + (revenue - standing.limit_cents).max(0),
        }
    })
}

/// How much of the month's revenue is above the limit: the months of a quarter fill the limit in their order.
/// `before_cents` and `through_cents` are the revenue of the quarter before the month and with it.
pub fn month_excess(limit_cents: i64, before_cents: i64, through_cents: i64, month_cents: i64) -> i64 {
    let above = |revenue: i64| (revenue - limit_cents).max(0);
    (above(through_cents) - above(before_cents)).clamp(0, month_cents.max(0))
}

/// `(revenue + excess × percent) × presumption`, rounded once.
fn presumed_base(revenue_cents: i64, excess_cents: i64, percent: i64, presumption_bps: i32) -> i64 {
    let raised = i128::from(revenue_cents) * 100 + i128::from(excess_cents) * i128::from(percent);
    round_div(raised * i128::from(presumption_bps), 1_000_000)
}

/// IRPJ and CSLL of the Lucro Presumido on the month's revenue. TODO(legal): IRPJ and CSLL are assessed per quarter (Lei 9.430/1996 art. 1º);
/// the monthly estimate applies the additional over `R$ 20.000` per month, which equals the quarterly `R$ 60.000` only
/// when revenue is even across the quarter.
// TODO(legal): no official act says how to split the CSLL of the first quarter of 2027, when the increase changes from
// 10% to 20% on 1 March (LC 239/2026, art. 15, I). Each month takes the increase of its own days.
pub fn presumido(revenue_cents: i64, increase: PresumptionIncrease, rates: &PresumidoRates) -> PresumidoResult {
    let revenue = revenue_cents.max(0);
    let excess = increase.excess_cents.clamp(0, revenue);
    let irpj_base = presumed_base(revenue, excess, increase.irpj_percent, rates.presumption_bps);
    let csll_base = presumed_base(revenue, excess, increase.csll_percent, rates.presumption_bps);
    PresumidoResult {
        irpj_base_cents: irpj_base,
        csll_base_cents: csll_base,
        irpj_cents: bps_of(irpj_base, rates.irpj_bps),
        irpj_additional_cents: bps_of(
            (irpj_base - rates.irpj_additional_threshold_cents).max(0),
            rates.irpj_additional_bps,
        ),
        csll_cents: bps_of(csll_base, rates.csll_bps),
    }
}

/// ISS of a firm that pays a fixed amount per professional (sociedade uniprofissional, Decreto-Lei 406/1968 art. 9º
/// §§1º-3º).
pub fn fixed_iss(per_professional_cents: i64, professionals: i32) -> i64 {
    per_professional_cents
        .saturating_mul(i64::from(professionals.max(0)))
        .max(0)
}

/// Splits the 4.65% that invoices from before the rules of 2027 withheld into CSLL (1%) and the rest, which was PIS
/// and COFINS.
pub fn split_csrf(csrf_cents: i64) -> (i64, i64) {
    let total = csrf_cents.max(0);
    let csll = round_div(i128::from(total) * 100, 465).min(total);
    (csll, total - csll)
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
