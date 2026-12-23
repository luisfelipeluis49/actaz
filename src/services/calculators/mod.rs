//! Legal calculators (#69, ADR 0070): pure functions with no I/O and no persisted client data.
//!
//! Money is `i64` cents and rates are [`fixed::Ratio`] values in parts per million, so no float reaches a monetary
//! value. Every calculator returns structured steps; the pt-BR labels, assumptions and the "simulação, não substitui
//! parecer" disclaimer live in `resources/js/i18n/calculadoras.ts`. Rules marked `TODO(legal)` in ADR 0070 are
//! pending the Gemini round in #81 and are shown to the user as assumptions.

pub mod fixed;
pub mod input;
pub mod severance;

use laravel::time::civil::Date;
use serde::Serialize;

use crate::services::document_obligations::days_between;
use fixed::{FACTOR_SCALE, PPM, Ratio, div_round, growth_factor, portion_cents};

/// Permission that gates every calculator (`calculadoras.usar`).
pub const USE_PERMISSION: &str = "calculadoras.usar";
/// Upper bound for any amount: R$ 100 000 000,00.
pub const MAX_AMOUNT_CENTS: i64 = 10_000_000_000;
/// Upper bound for a monthly rate: 10% a month.
pub const MAX_MONTHLY_RATE: Ratio = Ratio::from_ppm(100_000);
/// Upper bound for installment plans, in months.
pub const MAX_INSTALLMENT_MONTHS: u32 = 360;
/// Upper bound for the number of monthly index entries in one correction.
pub const MAX_INDEX_MONTHS: i64 = 600;
/// Upper bound for the period covered by one calculation, in days.
pub const MAX_PERIOD_DAYS: i64 = 365 * 60;
/// Commercial month used for pro-rata and monthly interest (TODO(legal), ADR 0070).
pub const COMMERCIAL_MONTH_DAYS: i64 = 30;
/// Error for any intermediate overflow while computing a schedule from the principal.
const PRINCIPAL_OVERFLOW: CalcError = CalcError::new("principal", "overflow");

/// A validation failure. `field` names the input and `reason` is a stable key that [`input`] translates to pt-BR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalcError {
    pub field: &'static str,
    pub reason: &'static str,
}

impl CalcError {
    pub const fn new(field: &'static str, reason: &'static str) -> Self {
        Self { field, reason }
    }
}

pub type CalcResult<T> = Result<T, CalcError>;

/// Rejects zero, negative and absurd amounts.
pub fn check_amount(field: &'static str, cents: i64) -> CalcResult<i64> {
    if (1..=MAX_AMOUNT_CENTS).contains(&cents) {
        Ok(cents)
    } else {
        Err(CalcError::new(field, "amount"))
    }
}

/// Accepts a monthly rate from 0% up to the monthly cap.
pub fn check_monthly_rate(field: &'static str, rate: Ratio) -> CalcResult<Ratio> {
    if rate >= Ratio::ZERO && rate <= MAX_MONTHLY_RATE {
        Ok(rate)
    } else {
        Err(CalcError::new(field, "rate"))
    }
}

fn month_number(date: Date) -> i64 {
    i64::from(date.year()) * 12 + i64::from(date.month()) - 1
}

fn month_from_number(number: i64) -> (i32, u32) {
    let year = number.div_euclid(12);
    let month = number.rem_euclid(12) + 1;
    (year as i32, month as u32)
}

// ---------------------------------------------------------------------------------------------------------------------
// Interest (simple and compound), pro-rata by days over a 30-day commercial month
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InterestMode {
    /// `P × r × days / 30`.
    Simple,
    /// `P × (1 + r)^(days / 30)`, with the partial month pro-rated linearly.
    Compound,
}

/// Interest on `principal` over `days` at a monthly rate `rate`, rounded half-up to cents.
///
/// Compound interest uses whole commercial months with exponent `floor(days / 30)` and pro-rates the remaining days
/// linearly on top, which is the reading recorded as `TODO(legal)` in ADR 0070.
pub fn interest(principal: i64, days: i64, rate: Ratio, mode: InterestMode) -> Option<i64> {
    if days < 0 {
        return None;
    }
    match mode {
        InterestMode::Simple => {
            let numerator = i128::from(principal)
                .checked_mul(i128::from(rate.ppm()))?
                .checked_mul(i128::from(days))?;
            let interest = div_round(numerator, PPM * i128::from(COMMERCIAL_MONTH_DAYS))?;
            i64::try_from(interest).ok()
        }
        InterestMode::Compound => {
            let whole = u32::try_from(days / COMMERCIAL_MONTH_DAYS).ok()?;
            let remainder = days % COMMERCIAL_MONTH_DAYS;
            let rate_scaled = i128::from(rate.ppm()) * (FACTOR_SCALE / PPM);
            let partial = FACTOR_SCALE
                + div_round(
                    rate_scaled.checked_mul(i128::from(remainder))?,
                    i128::from(COMMERCIAL_MONTH_DAYS),
                )?;
            let factor = div_round(growth_factor(rate, whole)?.checked_mul(partial)?, FACTOR_SCALE)?;
            let total = div_round(i128::from(principal).checked_mul(factor)?, FACTOR_SCALE)?;
            i64::try_from(total).ok()?.checked_sub(principal)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Monetary correction by monthly index, plus interest
// ---------------------------------------------------------------------------------------------------------------------

/// One user-entered monthly index value (for example, the monthly percentage of an official index).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyIndex {
    pub year: i32,
    pub month: u32,
    pub rate: Ratio,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndexStep {
    pub year: i32,
    pub month: u32,
    pub rate_ppm: i64,
    pub before: i64,
    pub after: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CorrectionResult {
    pub principal: i64,
    pub start: String,
    pub end: String,
    pub steps: Vec<IndexStep>,
    pub corrected: i64,
    pub correction: i64,
    pub days: i64,
    pub interest_mode: InterestMode,
    pub interest_rate_ppm: i64,
    pub interest: i64,
    pub total: i64,
}

/// The months that need an index value for a debt from `start` to `end`: every month after the start month, up to
/// and including the end month. The start month's index is not applied (TODO(legal), ADR 0070).
pub fn expected_index_months(start: Date, end: Date) -> CalcResult<Vec<(i32, u32)>> {
    let first = month_number(start) + 1;
    let last = month_number(end);
    if last - first + 1 > MAX_INDEX_MONTHS {
        return Err(CalcError::new("end", "period"));
    }
    Ok((first..=last).map(month_from_number).collect())
}

/// Calendar days from `start` to `end`, rejecting a reversed or over-long period.
fn checked_period_days(start: Date, end: Date) -> CalcResult<i64> {
    let days = days_between(start, end);
    if days < 0 {
        return Err(CalcError::new("end", "order"));
    }
    if days > MAX_PERIOD_DAYS {
        return Err(CalcError::new("end", "period"));
    }
    Ok(days)
}

/// The index series must cover exactly the expected months, in any order.
fn check_index_months(indices: &[MonthlyIndex], expected: &[(i32, u32)]) -> CalcResult<()> {
    let mut provided: Vec<(i32, u32)> = indices.iter().map(|entry| (entry.year, entry.month)).collect();
    provided.sort_unstable();
    let mut wanted = expected.to_vec();
    wanted.sort_unstable();
    if provided != wanted {
        return Err(CalcError::new("indices", "index_months"));
    }
    Ok(())
}

/// Applies each month's index in order and returns the steps with the final corrected amount.
fn apply_index_steps(
    principal: i64,
    expected: Vec<(i32, u32)>,
    indices: &[MonthlyIndex],
) -> CalcResult<(Vec<IndexStep>, i64)> {
    let mut steps = Vec::with_capacity(expected.len());
    let mut current = principal;
    for (year, month) in expected {
        let entry = indices
            .iter()
            .find(|entry| entry.year == year && entry.month == month)
            .ok_or(CalcError::new("indices", "index_months"))?;
        let rate = check_monthly_rate("indices", entry.rate)?;
        let after =
            portion_cents(current, PPM + i128::from(rate.ppm())).ok_or(CalcError::new("indices", "overflow"))?;
        steps.push(IndexStep {
            year,
            month,
            rate_ppm: rate.ppm(),
            before: current,
            after,
        });
        current = after;
    }
    Ok((steps, current))
}

/// Corrects `principal` month by month with the given index series, rounding half-up to cents after each month,
/// then adds interest over the calendar days between `start` and `end`.
pub fn correct_debt(
    principal: i64,
    start: Date,
    end: Date,
    indices: &[MonthlyIndex],
    interest_rate: Ratio,
    mode: InterestMode,
) -> CalcResult<CorrectionResult> {
    let principal = check_amount("principal", principal)?;
    let interest_rate = check_monthly_rate("interest_rate", interest_rate)?;
    let days = checked_period_days(start, end)?;
    let expected = expected_index_months(start, end)?;
    check_index_months(indices, &expected)?;
    let (steps, corrected) = apply_index_steps(principal, expected, indices)?;
    let interest_amount =
        interest(corrected, days, interest_rate, mode).ok_or(CalcError::new("interest_rate", "overflow"))?;
    let total = corrected
        .checked_add(interest_amount)
        .ok_or(CalcError::new("principal", "overflow"))?;

    Ok(CorrectionResult {
        principal,
        start: iso_date(start),
        end: iso_date(end),
        steps,
        corrected,
        correction: corrected - principal,
        days,
        interest_mode: mode,
        interest_rate_ppm: interest_rate.ppm(),
        interest: interest_amount,
        total,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Percentage fee (honorários) and instalment simulator (Price and SAC)
// ---------------------------------------------------------------------------------------------------------------------

/// `base × percent`, rounded half-up to cents. The percent must be above zero and at most 100%.
pub fn percentage_fee(base: i64, percent: Ratio) -> CalcResult<i64> {
    let base = check_amount("base", base)?;
    if percent <= Ratio::ZERO || percent > Ratio::from_ppm(1_000_000) {
        return Err(CalcError::new("percent", "rate"));
    }
    portion_cents(base, i128::from(percent.ppm())).ok_or(CalcError::new("base", "overflow"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AmortizationSystem {
    /// Constant instalments (Tabela Price).
    Price,
    /// Constant amortization (SAC).
    Sac,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installment {
    pub number: u32,
    pub instalment: i64,
    pub interest: i64,
    pub amortization: i64,
    pub balance: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallmentPlan {
    pub principal: i64,
    pub months: u32,
    pub rate_ppm: i64,
    pub system: AmortizationSystem,
    pub rows: Vec<Installment>,
    pub total_paid: i64,
    pub total_interest: i64,
}

/// Builds the schedule for `principal` over `months` at the monthly `rate`.
///
/// Every interest amount is rounded half-up to cents. Price keeps the instalment constant except that the last one
/// absorbs the rounding residual. SAC rounds the constant amortization down and gives the last month the remainder.
/// In both systems the amortizations add up to the principal and the final balance is zero.
pub fn installment_plan(
    principal: i64,
    months: u32,
    rate: Ratio,
    system: AmortizationSystem,
) -> CalcResult<InstallmentPlan> {
    let principal = check_amount("principal", principal)?;
    let rate = check_monthly_rate("rate", rate)?;
    if !(1..=MAX_INSTALLMENT_MONTHS).contains(&months) {
        return Err(CalcError::new("months", "months"));
    }
    let price = price_instalment(principal, rate, months, system)?;
    let (rows, total_paid, total_interest) = amortization_schedule(principal, months, rate, price)?;

    Ok(InstallmentPlan {
        principal,
        months,
        rate_ppm: rate.ppm(),
        system,
        rows,
        total_paid,
        total_interest,
    })
}

/// Constant Price instalment (PMT = P × i × F / (F − 1), F = (1 + i)^n). `None` for SAC.
fn price_instalment(principal: i64, rate: Ratio, months: u32, system: AmortizationSystem) -> CalcResult<Option<i64>> {
    match system {
        AmortizationSystem::Sac => Ok(None),
        AmortizationSystem::Price if rate == Ratio::ZERO => {
            let value = div_round(i128::from(principal), i128::from(months))
                .and_then(|v| i64::try_from(v).ok())
                .ok_or(PRINCIPAL_OVERFLOW)?;
            Ok(Some(value))
        }
        AmortizationSystem::Price => {
            // The scale factors cancel: numerator P·i_S·F_S over denominator S·(F_S − S).
            let rate_scaled = i128::from(rate.ppm()) * (FACTOR_SCALE / PPM);
            let factor = growth_factor(rate, months).ok_or(PRINCIPAL_OVERFLOW)?;
            let numerator = i128::from(principal)
                .checked_mul(rate_scaled)
                .and_then(|value| value.checked_mul(factor))
                .ok_or(PRINCIPAL_OVERFLOW)?;
            let denominator = FACTOR_SCALE
                .checked_mul(factor - FACTOR_SCALE)
                .ok_or(PRINCIPAL_OVERFLOW)?;
            let pmt = div_round(numerator, denominator).ok_or(PRINCIPAL_OVERFLOW)?;
            Ok(Some(i64::try_from(pmt).map_err(|_| PRINCIPAL_OVERFLOW)?))
        }
    }
}

/// Walks the schedule month by month and returns the rows with the total paid and total interest.
fn amortization_schedule(
    principal: i64,
    months: u32,
    rate: Ratio,
    price: Option<i64>,
) -> CalcResult<(Vec<Installment>, i64, i64)> {
    let rate_scaled = i128::from(rate.ppm()) * (FACTOR_SCALE / PPM);
    let sac_amortization = principal / i64::from(months);
    let mut balance = principal;
    let mut rows = Vec::with_capacity(months as usize);
    let mut total_paid: i64 = 0;
    let mut total_interest: i64 = 0;
    for number in 1..=months {
        let interest_scaled = i128::from(balance).checked_mul(rate_scaled).ok_or(PRINCIPAL_OVERFLOW)?;
        let interest_amount = i64::try_from(div_round(interest_scaled, FACTOR_SCALE).ok_or(PRINCIPAL_OVERFLOW)?)
            .map_err(|_| PRINCIPAL_OVERFLOW)?;
        let amortization = if number == months {
            balance
        } else {
            match price {
                Some(instalment) => instalment - interest_amount,
                None => sac_amortization,
            }
        };
        let instalment = amortization + interest_amount;
        balance -= amortization;
        total_paid += instalment;
        total_interest += interest_amount;
        rows.push(Installment {
            number,
            instalment,
            interest: interest_amount,
            amortization,
            balance,
        });
    }
    Ok((rows, total_paid, total_interest))
}

/// ISO date for JSON output (`yyyy-mm-dd`).
pub fn iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}
