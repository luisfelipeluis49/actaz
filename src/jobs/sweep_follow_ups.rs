//! Hourly follow-up sweep (#36, ADR 0024). Marks follow-ups due on or before today (São Paulo) as due for the
//! responsible lawyer, or for the Administrators when no one is responsible. Logs counts only. Idempotent, and it
//! never sends anything to a lead.

use laravel::queue::{Queueable, job};

use crate::services::follow_ups;

#[derive(Queueable)]
pub struct SweepFollowUps;

#[job(name = "follow_ups.sweep", tries = 1)]
impl SweepFollowUps {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = follow_ups::sweep(laravel::now().timestamp()).await?;

        tracing::info!(
            due = report.due,
            cancelled = report.cancelled,
            "follow-up sweep finished"
        );

        Ok(())
    }
}
