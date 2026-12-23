use laravel::queue::{Queueable, job};

use crate::services::stagnation;

/// Daily stagnation sweep (#31): opens, refreshes and resolves alerts for active cases without movement.
/// Idempotent; see `docs/domain/stagnation-alerts.md`.
#[derive(Queueable)]
pub struct DetectStagnation;

#[job(name = "app::jobs::detect_stagnation::DetectStagnation")]
impl DetectStagnation {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = stagnation::sweep(laravel::now().timestamp()).await?;

        tracing::info!(
            opened = report.opened,
            refreshed = report.refreshed,
            resolved = report.resolved,
            suppressed = report.suppressed,
            "stagnation sweep finished"
        );

        Ok(())
    }
}
