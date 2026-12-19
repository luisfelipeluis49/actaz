use laravel::time::civil::{self, Date, Weekday};
use laravel::time::{Timestamp, ToSpan};

use crate::models::scheduled_report::{FREQUENCY_DAILY, FREQUENCY_MONTHLY, FREQUENCY_WEEKLY};
use crate::services::crm_reports::Filters;
use crate::services::reports::Period;

pub const TIMEZONE: &str = "America/Sao_Paulo";
const DELIVERY_HOUR: i8 = 7;
const DELIVERY_MINUTE: i8 = 30;

/// Converts a civil date in `America/Sao_Paulo` to the scheduled delivery instant (07:30 BRT).
pub fn delivery_timestamp(date: Date) -> laravel::Result<Timestamp> {
    Ok(date
        .at(DELIVERY_HOUR, DELIVERY_MINUTE, 0, 0)
        .in_tz(TIMEZONE)?
        .timestamp())
}

/// Computes the next delivery instant strictly after `now` in `America/Sao_Paulo`.
///
/// `day_of_week` uses `0 = domingo .. 6 = sábado`. `day_of_month` is `1..=28`.
pub fn compute_next_run_at(
    now: Timestamp,
    frequency: &str,
    day_of_week: Option<i16>,
    day_of_month: Option<i16>,
) -> laravel::Result<Timestamp> {
    let local_date = now.in_tz(TIMEZONE)?.date();
    match frequency {
        FREQUENCY_DAILY => next_daily(now, local_date),
        FREQUENCY_WEEKLY => next_weekly(now, local_date, day_of_week.unwrap_or(1)),
        FREQUENCY_MONTHLY => next_monthly(now, local_date, day_of_month.unwrap_or(1)),
        _ => Err(laravel::abort(422)),
    }
}

fn next_daily(now: Timestamp, today: Date) -> laravel::Result<Timestamp> {
    let candidate = delivery_timestamp(today)?;
    if candidate > now {
        return Ok(candidate);
    }
    let tomorrow = today.checked_add(1.days())?;
    delivery_timestamp(tomorrow)
}

fn next_weekly(now: Timestamp, today: Date, target_dow: i16) -> laravel::Result<Timestamp> {
    let target = target_dow.clamp(0, 6);
    let current = weekday_index(today.weekday());
    let mut offset = i64::from((target - current + 7) % 7);
    if offset == 0 && delivery_timestamp(today)? <= now {
        offset = 7;
    }
    let target_date = today.checked_add(offset.days())?;
    delivery_timestamp(target_date)
}

fn next_monthly(now: Timestamp, today: Date, day_of_month: i16) -> laravel::Result<Timestamp> {
    let day = i8::try_from(day_of_month.clamp(1, 28)).unwrap_or(1);
    let current_month_date = civil::date(today.year(), today.month(), day);
    let candidate = delivery_timestamp(current_month_date)?;
    if candidate > now {
        return Ok(candidate);
    }
    let (next_year, next_month) = if today.month() == 12 {
        (today.year() + 1, 1)
    } else {
        (today.year(), today.month() + 1)
    };
    delivery_timestamp(civil::date(next_year, next_month, day))
}

fn weekday_index(weekday: Weekday) -> i16 {
    match weekday {
        Weekday::Sunday => 0,
        Weekday::Monday => 1,
        Weekday::Tuesday => 2,
        Weekday::Wednesday => 3,
        Weekday::Thursday => 4,
        Weekday::Friday => 5,
        Weekday::Saturday => 6,
    }
}

/// Builds a rolling `Period` covering `period_months` (1..=36) ending at `today`'s month.
pub fn period_for_months(today: Date, period_months: i32) -> Period {
    let months = period_months.clamp(1, 36);
    let to = civil::date(today.year(), today.month(), 1);
    let from = shift_months(to, 1 - months);
    let until = shift_months(to, 1);
    Period {
        filters: Filters {
            from,
            to,
            area: None,
            channel: None,
        },
        from,
        until,
    }
}

fn shift_months(first_of_month: Date, delta: i32) -> Date {
    let total = i32::from(first_of_month.year()) * 12 + i32::from(first_of_month.month() - 1) + delta;
    let year = i16::try_from(total.div_euclid(12)).unwrap_or(first_of_month.year());
    let month = i8::try_from(total.rem_euclid(12) + 1).unwrap_or(1);
    civil::date(year, month, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_advances_past_delivery_hour() {
        let before: Timestamp = "2026-12-19T10:00:00Z".parse().unwrap();
        let after: Timestamp = "2026-12-19T10:30:00Z".parse().unwrap();
        let same_day = compute_next_run_at(before, FREQUENCY_DAILY, None, None).unwrap();
        let next_day = compute_next_run_at(after, FREQUENCY_DAILY, None, None).unwrap();
        assert_eq!(same_day.in_tz(TIMEZONE).unwrap().date(), civil::date(2026, 12, 19));
        assert_eq!(next_day.in_tz(TIMEZONE).unwrap().date(), civil::date(2026, 12, 20));
    }

    #[test]
    fn weekly_picks_next_matching_weekday() {
        // 2026-12-19 is Saturday (6).
        let now: Timestamp = "2026-12-19T12:00:00Z".parse().unwrap();
        let monday = compute_next_run_at(now, FREQUENCY_WEEKLY, Some(1), None).unwrap();
        let next_sat = compute_next_run_at(now, FREQUENCY_WEEKLY, Some(6), None).unwrap();
        assert_eq!(monday.in_tz(TIMEZONE).unwrap().date(), civil::date(2026, 12, 21));
        assert_eq!(next_sat.in_tz(TIMEZONE).unwrap().date(), civil::date(2026, 12, 26));
    }

    #[test]
    fn monthly_rolls_over_year_boundary() {
        let now: Timestamp = "2026-12-19T12:00:00Z".parse().unwrap();
        let dec25 = compute_next_run_at(now, FREQUENCY_MONTHLY, None, Some(25)).unwrap();
        let jan05 = compute_next_run_at(now, FREQUENCY_MONTHLY, None, Some(5)).unwrap();
        assert_eq!(dec25.in_tz(TIMEZONE).unwrap().date(), civil::date(2026, 12, 25));
        assert_eq!(jan05.in_tz(TIMEZONE).unwrap().date(), civil::date(2027, 1, 5));
    }

    #[test]
    fn period_for_months_builds_inclusive_span() {
        let period = period_for_months(civil::date(2026, 12, 19), 12);
        assert_eq!(period.from, civil::date(2026, 1, 1));
        assert_eq!(period.filters.to, civil::date(2026, 12, 1));
        assert_eq!(period.until, civil::date(2027, 1, 1));
    }
}
