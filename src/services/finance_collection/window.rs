//! Contact-timezone business-day window and 48-hour backlog expiry rules (#48, #437, ADR 0040).

use laravel::time::civil::{Date, Weekday};
use laravel::time::{Timestamp, ToSpan, ZonedDateTime};

use crate::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};

pub const BACKLOG_MAX_AGE_HOURS: i64 = 48;
const BACKLOG_BUSINESS_DAYS: u8 = 2;

pub fn effective_timezone(tz: Option<&str>) -> &str {
    tz.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("America/Sao_Paulo")
}

/// Converts `ts` into `tz`, falling back to `America/Sao_Paulo` if `tz` is unknown.
pub fn local_time(ts: Timestamp, tz: &str) -> laravel::Result<ZonedDateTime> {
    match ts.in_tz(tz) {
        Ok(zdt) => Ok(zdt),
        Err(_) => ts.in_tz("America/Sao_Paulo").map_err(Into::into),
    }
}

pub fn national_business_day(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !NationalCalendar
            .non_working_reason(&CourtRef::unknown(), date)
            .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

pub fn next_reminder_date(mut date: Date) -> Date {
    for _ in 0..14 {
        if national_business_day(date) {
            return date;
        }
        date = date.checked_add(1.day()).expect("reminder dates stay within calendar");
    }
    date
}

pub fn next_send_slot(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    if national_business_day(date) {
        if hour < 8 {
            return (date, 9, 0);
        }
        if hour < 18 || (hour == 18 && minute == 0) {
            return (date, hour, minute);
        }
    }
    let next = if national_business_day(date) && (hour > 18 || (hour == 18 && minute > 0)) {
        date.checked_add(1.day()).expect("reminder dates stay within calendar")
    } else {
        date
    };
    (next_reminder_date(next), 9, 0)
}

/// True when `local` falls inside the 08:00–18:00 national business-day window (ADR 0040).
pub fn is_within_send_window(local: &ZonedDateTime) -> bool {
    let hour = local.hour() as u8;
    let minute = local.minute() as u8;
    let second = local.second() as u8;
    national_business_day(local.date()) && hour >= 8 && (hour < 18 || (hour == 18 && minute == 0 && second == 0))
}

/// Next valid 08:00–18:00 national business-day slot on or after `local`, opening at 08:00.
pub fn next_window_slot(local: &ZonedDateTime) -> (Date, u8, u8) {
    let mut hour = local.hour() as u8;
    let mut minute = local.minute() as u8;
    if local.second() > 0 {
        minute += 1;
        if minute >= 60 {
            minute = 0;
            hour += 1;
        }
    }
    next_delivery_slot(local.date(), hour, minute)
}

fn next_delivery_slot(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    if national_business_day(date) {
        if hour < 8 {
            return (date, 8, 0);
        }
        if hour < 18 || (hour == 18 && minute == 0) {
            return (date, hour, minute);
        }
    }
    let next = if national_business_day(date) && (hour > 18 || (hour == 18 && minute > 0)) {
        date.checked_add(1.day()).expect("reminder dates stay within calendar")
    } else {
        date
    };
    (next_reminder_date(next), 8, 0)
}

fn resolved_tz(ts: Timestamp, tz: &str) -> &str {
    if ts.in_tz(tz).is_ok() { tz } else { "America/Sao_Paulo" }
}

/// First allowed 08:00–18:00 national business-day slot on or after `ts` in `tz`.
pub fn first_allowed_slot(ts: Timestamp, tz: &str) -> laravel::Result<ZonedDateTime> {
    let zone = resolved_tz(ts, tz);
    let local = ts.in_tz(zone)?;
    if is_within_send_window(&local) {
        return Ok(local);
    }
    let (date, hour, minute) = next_window_slot(&local);
    date.at(hour as i8, minute as i8, 0, 0).in_tz(zone).map_err(Into::into)
}

/// Next allowed send timestamp strictly after an out-of-window `local` instant.
pub fn next_window_timestamp(local: &ZonedDateTime, tz: &str) -> laravel::Result<Timestamp> {
    let zone = resolved_tz(local.timestamp(), tz);
    let (date, hour, minute) = next_window_slot(local);
    Ok(date.at(hour as i8, minute as i8, 0, 0).in_tz(zone)?.timestamp())
}

/// Expiry deadline: 48 hours of national business-day time (2 business days) after the first allowed sending slot.
/// Skips weekends and national holidays (including multi-day holidays) so a Friday-evening or pre-holiday reminder
/// never expires before the next business window opens.
pub fn backlog_expires_at(scheduled_at: Timestamp, tz: &str) -> laravel::Result<Timestamp> {
    let zone = resolved_tz(scheduled_at, tz);
    let start = first_allowed_slot(scheduled_at, zone)?;
    let mut date = start.date();
    let mut added = 0_u8;
    while added < BACKLOG_BUSINESS_DAYS {
        date = date.checked_add(1.day()).map_err(|_| laravel::abort(500))?;
        if national_business_day(date) {
            added += 1;
        }
    }
    Ok(date
        .at(start.hour(), start.minute(), start.second(), 0)
        .in_tz(zone)?
        .timestamp())
}

/// True when `now` is past the 48-hour business-day expiry window measured from `scheduled_at`'s first allowed slot.
pub fn is_backlog_expired(scheduled_at: Timestamp, tz: &str, now: Timestamp) -> laravel::Result<bool> {
    Ok(now > backlog_expires_at(scheduled_at, tz)?)
}
