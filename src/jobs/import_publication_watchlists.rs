//! Scheduled DJEN party-name and custom-term watchlist import (#217).
//!
//! Off by default (`DJEN_WATCHLIST_ENABLED=false`) while DJEN commercial terms remain tracked
//! under #81. Shares the process-wide `DJEN_LIMITER` with targeted OAB/CNJ imports.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::config::services::Djen;
use crate::jobs::import_publications::FIRM_TIMEZONE;
use crate::services::publications::DjenPublicationSource;
use crate::services::publications::import::{RECHECK_BUSINESS_DAYS, recheck_start};
use crate::services::publications::watchlist::import_watchlist_all_firms;

#[derive(Queueable, Default)]
pub struct ImportPublicationWatchlists {}

#[job(name = "publications.watchlist.import", tries = 1, timeout = 180.minutes())]
impl ImportPublicationWatchlists {
    pub async fn handle(self, config: Section<Djen>) -> laravel::Result<()> {
        if !config.watchlist_enabled {
            return Ok(());
        }

        let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
        let from = recheck_start(today, RECHECK_BUSINESS_DAYS);
        let source = DjenPublicationSource::new(config.base_url.clone());

        let summary = import_watchlist_all_firms(&source, from, today).await?;
        tracing::info!(
            queries = summary.queries,
            failed = summary.failed_queries,
            seen = summary.items_seen,
            inserted = summary.hits_inserted,
            "publication watchlist import finished"
        );

        Ok(())
    }
}
