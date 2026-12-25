//! The IP address and browser name that the public website stores with a consent (#510). Legal basis: legitimate
//! interest of the firm (LGPD art. 7º IX with art. 10), for the security of the site, protection against bots and
//! fraud, and technical audit. Six months after the submission both values are erased; the consent evidence stays.

use laravel::db;
use laravel::time::civil;

use super::with_erasure;
use crate::support::civil_periods::add_months_cc132;

/// Months the two values are kept: the same length as the access records of Lei 12.965/2014 art. 15.
pub const ORIGIN_RETENTION_MONTHS: i64 = 6;

/// Rows one transaction erases.
const BATCH: i64 = 500;

/// The last day the values of a submission made on `anchor` are kept.
fn kept_until(anchor: civil::Date) -> civil::Date {
    add_months_cc132(anchor, ORIGIN_RETENTION_MONTHS)
}

/// Submissions made before this date are past their period on `today`. Several days can share their last day (29, 30
/// and 31 August all end on 1 March), so it steps back until the day before is really over.
fn cutoff(today: civil::Date) -> civil::Date {
    let mut day = add_months_cc132(today, -ORIGIN_RETENTION_MONTHS);
    while let Ok(previous) = day.yesterday()
        && kept_until(previous) >= today
    {
        day = previous;
    }
    day
}

/// Erases both values of every consent past its period, of every firm, one batch per transaction. Returns how many
/// rows changed; a second run on the same day returns zero.
pub(super) async fn erase(today: civil::Date) -> laravel::Result<u64> {
    let cutoff = cutoff(today);
    let mut erased = 0;
    loop {
        let batch = erase_batch(cutoff).await?;
        erased += batch;
        if batch < BATCH.unsigned_abs() {
            return Ok(erased);
        }
    }
}

/// A retention period runs for every firm alike, so the query has no `firm_id` filter.
async fn erase_batch(cutoff: civil::Date) -> laravel::Result<u64> {
    let limit = BATCH;
    with_erasure(async || {
        db::query!(
            "UPDATE contact_consents SET ip_address = NULL, user_agent = NULL
             WHERE id IN (
                SELECT id FROM contact_consents
                WHERE (ip_address IS NOT NULL OR user_agent IS NOT NULL)
                  AND recorded_at < ({cutoff}::date::timestamp AT TIME ZONE 'America/Sao_Paulo')
                ORDER BY id LIMIT {limit} FOR UPDATE
             )"
        )
        .update()
        .await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> civil::Date {
        s.parse().expect("date")
    }

    #[test]
    fn six_months_is_civil_arithmetic() {
        assert_eq!(cutoff(date("2027-09-15")), date("2027-03-15"));
        // 30 and 31 August have no same day in February, so they end on 1 March and are still kept that day.
        assert_eq!(kept_until(date("2027-08-31")), date("2028-03-01"));
        assert_eq!(cutoff(date("2028-03-01")), date("2027-08-30"));
        // 31 August minus six months is no date either: February is over, March is not.
        assert_eq!(cutoff(date("2027-08-31")), date("2027-03-01"));
    }
}
