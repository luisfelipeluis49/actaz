//! Daily court-movement check (#70, ADR 0073). Off unless an aggregator key is configured (`JUDIT_API_KEY`). Fetches the
//! movements of every active monitor within the provider's rate limit, upserts the new ones idempotently and notifies the
//! people who may see the case. Never creates a deadline. Logs counts only.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::queue::{Queueable, job};

use crate::config::services::ProcessMonitoring;
use crate::services::process_monitoring::{self, ProcessSourceOverride, rate_limiter};

/// `tries = 1`: a retry would only spend the provider's rate budget again; the next daily run picks up the rest.
#[derive(Queueable, Default)]
pub struct SweepProcessMonitors {}

#[job(name = "process_monitoring.sweep", tries = 1, timeout = 90.minutes())]
impl SweepProcessMonitors {
    pub async fn handle(
        self,
        config: Section<ProcessMonitoring>,
        over: Inject<ProcessSourceOverride>,
    ) -> laravel::Result<()> {
        let Some(source) = process_monitoring::resolve_source(&over, &config)? else {
            return Ok(());
        };
        let report = Box::pin(process_monitoring::sweep(&*source, &rate_limiter::shared())).await?;
        tracing::info!(
            checked = report.checked,
            failed = report.failed,
            new_movements = report.new_movements,
            notified = report.notified,
            rate_limited = report.rate_limited,
            "process monitoring sweep finished"
        );
        Ok(())
    }
}
