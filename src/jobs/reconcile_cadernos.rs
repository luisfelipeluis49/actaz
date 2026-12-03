//! Daily DJEN caderno reconciliation (#89). Runs only with `DJEN_IMPORT_ENABLED` and `DJEN_CADERNO_ENABLED`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::config::services::Djen;
use crate::services::publications::import::recheck_start;
use crate::services::publications::rate_limiter::DJEN_LIMITER;
use crate::services::publications::reconciliation::{DjenCadernoSource, reconcile_all};

const FIRM_TIMEZONE: &str = "America/Sao_Paulo";

/// Reconciles the previous business day's cadernos: by then the targeted queries (#27), which re-check the last
/// business days every morning, have had their chance, so whatever the caderno adds was really missed.
#[derive(Queueable, Default)]
pub struct ReconcileCadernos {}

#[job(name = "publications.caderno_reconciliation", tries = 1, timeout = 180.minutes())]
impl ReconcileCadernos {
    pub async fn handle(self, config: Section<Djen>) -> laravel::Result<()> {
        if !(config.import_enabled && config.caderno_enabled) {
            return Ok(());
        }

        let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
        let date = recheck_start(today, 1);
        let source = DjenCadernoSource::new(config.base_url.clone(), DJEN_LIMITER.clone());
        let summary = reconcile_all(&source, date).await?;
        tracing::info!(
            tribunals = summary.tribunals,
            runs = summary.runs,
            missed = summary.missed,
            "DJEN caderno reconciliation finished"
        );

        Ok(())
    }
}
