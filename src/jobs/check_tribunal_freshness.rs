//! Daily DJEN tribunal freshness check (#90). Runs only with `DJEN_IMPORT_ENABLED` and `DJEN_FRESHNESS_ENABLED`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::config::services::Djen;
use crate::services::publications::freshness::{fetch_statuses, store_statuses};
use crate::services::publications::rate_limiter::DJEN_LIMITER;

/// One request to `GET /api/v1/comunicacao/tribunal`, then an upsert of `djen_tribunals`. A failed check keeps the
/// previous dates (and their `checked_at`), so the warnings never clear because of an outage.
#[derive(Queueable, Default)]
pub struct CheckTribunalFreshness {}

#[job(name = "publications.tribunal_freshness", tries = 1, timeout = 10.minutes())]
impl CheckTribunalFreshness {
    pub async fn handle(self, config: Section<Djen>) -> laravel::Result<()> {
        if !(config.import_enabled && config.freshness_enabled) {
            return Ok(());
        }

        match fetch_statuses(&config.base_url, &DJEN_LIMITER).await {
            Ok(statuses) => {
                let stored = store_statuses(&statuses, laravel::now().timestamp()).await?;
                tracing::info!(tribunals = stored, "DJEN tribunal freshness check finished");
            }
            Err(error) => tracing::warn!(%error, "DJEN tribunal freshness check failed"),
        }

        Ok(())
    }
}
