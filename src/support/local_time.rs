//! The local time of a law firm. Storage stays in UTC.

use laravel::time::{Timestamp, civil};

/// Dates and times are shown and typed in this zone.
pub const TIMEZONE: &str = "America/Sao_Paulo";

pub fn local_today() -> laravel::Result<civil::Date> {
    Ok(laravel::now().in_tz(TIMEZONE)?.date())
}

/// The first instant of `date` in São Paulo, as UTC.
pub fn local_day_start(date: civil::Date) -> laravel::Result<Timestamp> {
    Ok(date.at(0, 0, 0, 0).in_tz(TIMEZONE)?.timestamp())
}
