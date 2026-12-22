//! Every-minute recovery of filing packages stuck in `submitting` after a crash or error (#436).
//! Transitions stale rows to `handoff_required` so lawyers can check the court and record receipts.
//! Idempotent; logs counts only.

use laravel::queue::{Queueable, job};
use laravel::time::ToSpan;

use crate::services::court_filing::{STALE_SUBMITTING_MINUTES, recover_stale_submitting_packages};

#[derive(Queueable)]
pub struct SweepStalledFilingSubmissions;

#[job(name = "court_filing.sweep_stalled_submitting", tries = 1)]
impl SweepStalledFilingSubmissions {
    pub async fn handle(self) -> laravel::Result<()> {
        let cutoff = laravel::now().timestamp() - STALE_SUBMITTING_MINUTES.minutes();
        let recovered = recover_stale_submitting_packages(cutoff).await?;
        tracing::info!(recovered, "stalled court-filing submission sweep finished");
        Ok(())
    }
}
