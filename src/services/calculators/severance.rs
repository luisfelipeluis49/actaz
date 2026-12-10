//! Labour severance (verbas rescisórias, #69, ADR 0070): dismissal without just cause, with the notice paid in cash.
//!
//! Each rule below is a reading that is still pending the legal round in #81. The HTTP layer shows them as explicit
//! assumptions. Known `TODO(legal)` points:
//! - the notice grows by 3 days for each full year after the first (Lei 12.506/2011), capped at 90 days;
//! - the indemnified notice moves the end of the service period forward for the 13º and vacation counts (CLT art. 487,
//!   §1, read as projecting the end of the contract);
//! - the 15-day fraction rule (Lei 4.090/1962, art. 1º, §1º) applies to the 13º and to vacation months alike;
//! - the day count for the balance of salary uses a commercial month of 30 days and caps the day of the month at 30;
//! - no unpaid ("vencidas") vacation and no variable pay are included.

use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::Serialize;

use super::fixed::div_round;
use super::{CalcError, CalcResult, MAX_AMOUNT_CENTS, check_amount, iso_date};
use crate::services::document_obligations::{add_months_clamped, days_between};

pub const NOTICE_BASE_DAYS: i64 = 30;
pub const NOTICE_EXTRA_DAYS_PER_YEAR: i64 = 3;
pub const NOTICE_MAX_DAYS: i64 = 90;
pub const FGTS_FINE_PERCENT: i64 = 40;
pub const MAX_SERVICE_YEARS: i64 = 60;
/// Fraction of a month from which it counts as a full month (Lei 4.090/1962, art. 1º, §1º).
pub const FRACTION_THRESHOLD_DAYS: i64 = 15;

/// Keys that the frontend translates. Each item's `quantity` is in `unit`.
pub const KEY_SALDO: &str = "saldo_salario";
pub const KEY_AVISO: &str = "aviso_previo";
pub const KEY_DECIMO: &str = "decimo_terceiro";
pub const KEY_FERIAS: &str = "ferias_proporcionais";
pub const KEY_TERCO: &str = "terco_ferias";
pub const KEY_MULTA_FGTS: &str = "multa_fgts";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeveranceInput {
    /// Monthly base salary in cents.
    pub salary: i64,
    pub admission: Date,
    pub dismissal: Date,
    /// The FGTS balance the user reads from the Caixa statement, in cents. Zero when unknown.
    pub fgts_balance: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeveranceItem {
    pub key: &'static str,
    pub quantity: i64,
    pub unit: &'static str,
    pub amount: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeveranceResult {
    pub salary: i64,
    pub admission: String,
    pub dismissal: String,
    pub projected_end: String,
    pub full_years: i64,
    pub notice_days: i64,
    pub thirteenth_months: i64,
    pub vacation_period_start: String,
    pub vacation_months: i64,
    pub fgts_balance: i64,
    pub items: Vec<SeveranceItem>,
    pub total: i64,
}

/// Whole years of service from `start` to `end`, counting only anniversaries that have already happened.
pub fn completed_years(start: Date, end: Date) -> i64 {
    let mut years = i64::from(end.year()) - i64::from(start.year());
    while years > 0 && add_months_clamped(start, years * 12) > end {
        years -= 1;
    }
    years.max(0)
}

/// Months in `start..=end` that count under the 15-day rule: a calendar month counts when at least 15 of its days
/// fall inside the period. A full month always counts.
pub fn months_counted(start: Date, end: Date) -> i64 {
    if start > end {
        return 0;
    }
    let last_month = (i64::from(end.year()), i64::from(end.month()));
    let mut cursor = Date::new(start.year(), start.month(), 1).unwrap_or(start);
    let mut count = 0;
    loop {
        let month_last = cursor.last_of_month();
        let from = if cursor < start { start } else { cursor };
        let to = if month_last > end { end } else { month_last };
        if days_between(from, to) + 1 >= FRACTION_THRESHOLD_DAYS {
            count += 1;
        }
        if (i64::from(cursor.year()), i64::from(cursor.month())) == last_month {
            break;
        }
        cursor = add_months_clamped(cursor, 1);
    }
    count
}

/// Notice days for the given years of service: 30 days, plus 3 days for each full year after the first, to 90 days.
pub fn notice_days(full_years: i64) -> i64 {
    let extra = ((full_years - 1).max(0) * NOTICE_EXTRA_DAYS_PER_YEAR).min(NOTICE_MAX_DAYS - NOTICE_BASE_DAYS);
    NOTICE_BASE_DAYS + extra
}

/// `salary × numerator / denominator`, rounded half-up to cents.
fn share(salary: i64, numerator: i64, denominator: i64) -> CalcResult<i64> {
    let value = div_round(i128::from(salary) * i128::from(numerator), i128::from(denominator))
        .ok_or(CalcError::new("salary", "overflow"))?;
    i64::try_from(value).map_err(|_| CalcError::new("salary", "overflow"))
}

pub fn severance(input: &SeveranceInput) -> CalcResult<SeveranceResult> {
    let salary = check_amount("salary", input.salary)?;
    if !(0..=MAX_AMOUNT_CENTS).contains(&input.fgts_balance) {
        return Err(CalcError::new("fgts_balance", "amount"));
    }
    if input.admission > input.dismissal {
        return Err(CalcError::new("dismissal", "order"));
    }
    let full_years = completed_years(input.admission, input.dismissal);
    if full_years > MAX_SERVICE_YEARS {
        return Err(CalcError::new("dismissal", "period"));
    }

    let notice = notice_days(full_years);
    let projected_end = input
        .dismissal
        .checked_add(notice.days())
        .ok()
        .ok_or(CalcError::new("dismissal", "period"))?;

    // Balance of salary: days worked in the dismissal month, on a 30-day commercial month.
    let salary_days = i64::from(input.dismissal.day()).min(NOTICE_BASE_DAYS);
    let salary_balance = share(salary, salary_days, NOTICE_BASE_DAYS)?;

    let notice_amount = share(salary, notice, NOTICE_BASE_DAYS)?;

    // 13º avos run from admission (or 1 January) to the projected end of the notice. When the notice crosses into
    // the next year, the dismissal year is counted up to 31 December and the next year's avos are added from 1 January.
    let thirteenth_months = {
        let mut months = 0;
        let mut year = input.dismissal.year();
        loop {
            let year_start = Date::new(year, 1, 1).unwrap_or(projected_end);
            let year_end = Date::new(year, 12, 31).unwrap_or(projected_end);
            let from = if input.admission > year_start {
                input.admission
            } else {
                year_start
            };
            let to = if projected_end < year_end {
                projected_end
            } else {
                year_end
            };
            months += months_counted(from, to);
            if year >= projected_end.year() {
                break;
            }
            year += 1;
        }
        months
    };
    let thirteenth = share(salary, thirteenth_months, 12)?;

    let vacation_start = add_months_clamped(input.admission, 12 * completed_years(input.admission, projected_end));
    let vacation_months = months_counted(vacation_start, projected_end).min(12);
    let vacation = share(salary, vacation_months, 12)?;
    let vacation_third = div_round(i128::from(vacation), 3)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(CalcError::new("salary", "overflow"))?;

    let fgts_fine = share(input.fgts_balance, FGTS_FINE_PERCENT, 100)?;

    let items = vec![
        SeveranceItem {
            key: KEY_SALDO,
            quantity: salary_days,
            unit: "days",
            amount: salary_balance,
        },
        SeveranceItem {
            key: KEY_AVISO,
            quantity: notice,
            unit: "days",
            amount: notice_amount,
        },
        SeveranceItem {
            key: KEY_DECIMO,
            quantity: thirteenth_months,
            unit: "months",
            amount: thirteenth,
        },
        SeveranceItem {
            key: KEY_FERIAS,
            quantity: vacation_months,
            unit: "months",
            amount: vacation,
        },
        SeveranceItem {
            key: KEY_TERCO,
            quantity: vacation_months,
            unit: "months",
            amount: vacation_third,
        },
        SeveranceItem {
            key: KEY_MULTA_FGTS,
            quantity: FGTS_FINE_PERCENT,
            unit: "percent",
            amount: fgts_fine,
        },
    ];
    let total = items
        .iter()
        .try_fold(0_i64, |acc, item| acc.checked_add(item.amount))
        .ok_or(CalcError::new("salary", "overflow"))?;

    Ok(SeveranceResult {
        salary,
        admission: iso_date(input.admission),
        dismissal: iso_date(input.dismissal),
        projected_end: iso_date(projected_end),
        full_years,
        notice_days: notice,
        thirteenth_months,
        vacation_period_start: iso_date(vacation_start),
        vacation_months,
        fgts_balance: input.fgts_balance,
        items,
        total,
    })
}
