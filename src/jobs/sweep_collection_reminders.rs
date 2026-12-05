//! Hourly collection reminder materialization (#48). The M7 delivery worker consumes `collection_outbox`.

use laravel::queue::{Queueable, job};

use crate::services::finance_collection;

#[derive(Queueable)]
pub struct SweepCollectionReminders;

#[job(name = "finance.collection_reminders.sweep", tries = 1)]
impl SweepCollectionReminders {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = finance_collection::sweep(laravel::now().timestamp()).await?;
        tracing::info!(
            queued = report.queued,
            cancelled = report.cancelled,
            tasks_created = report.tasks_created,
            "collection reminder sweep finished"
        );
        Ok(())
    }
}
