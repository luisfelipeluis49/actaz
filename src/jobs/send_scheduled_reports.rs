use laravel::queue::{Queueable, job};

use crate::services::reports::schedules;

#[derive(Default, Queueable)]
pub struct SendScheduledReports;

#[job]
impl SendScheduledReports {
    pub async fn handle(self) -> laravel::Result<()> {
        schedules::run_due_schedules(laravel::now().timestamp()).await?;
        Ok(())
    }
}
