//! Daily publication import (#27): after 03:00 America/Sao_Paulo, when DJEN's daily batches are ready
//! (spike 0007: "Os cadernos do dia atual são disponibilizados a partir das 03:00").

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;

use crate::config::services::Djen;
use crate::services::publications::DjenPublicationSource;
use crate::services::publications::import::{ImportPlan, import_all_firms};

pub const FIRM_TIMEZONE: &str = "America/Sao_Paulo";
/// Local hour of the run. The scheduler works in UTC, so the schedule checks this hour with [`is_import_hour`].
pub const IMPORT_HOUR: i8 = 3;

/// One run for every firm, through the process-wide DJEN rate limiter. `tries = 1`: the next day's run re-checks
/// the last business days anyway, and a retry would only spend the rate budget again.
#[derive(Queueable, Default)]
pub struct ImportPublications {}

#[job(name = "publications.import", tries = 1, timeout = 180.minutes())]
impl ImportPublications {
    pub async fn handle(self, config: Section<Djen>) -> laravel::Result<()> {
        if !config.import_enabled {
            return Ok(());
        }

        let local = laravel::now().in_tz(FIRM_TIMEZONE)?;
        let today = local.date();
        let plan = ImportPlan::daily(today, local.weekday() == laravel::time::civil::Weekday::Monday);
        let source = DjenPublicationSource::new(config.base_url.clone());

        let summary = import_all_firms(&source, &plan).await?;
        tracing::info!(
            queries = summary.queries,
            failed = summary.failed_queries,
            kept = summary.items_kept,
            new = summary.items_new,
            "publication import finished"
        );

        Ok(())
    }
}

/// Whether `now` falls in the 03:00 hour in São Paulo.
pub fn is_import_hour(now: Timestamp) -> laravel::Result<bool> {
    Ok(now.in_tz(FIRM_TIMEZONE)?.hour() == IMPORT_HOUR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(utc: &str) -> Timestamp {
        utc.parse().expect("timestamp")
    }

    #[test]
    fn runs_only_in_the_three_oclock_hour_in_sao_paulo() {
        assert!(is_import_hour(at("2026-12-03T06:15:00Z")).unwrap());
        assert!(!is_import_hour(at("2026-12-03T07:15:00Z")).unwrap());
        assert!(!is_import_hour(at("2026-12-03T05:59:00Z")).unwrap());
    }
}
