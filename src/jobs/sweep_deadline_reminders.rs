use laravel::queue::{Queueable, job};

use crate::services::notifications::sweeps;

#[derive(Default, Queueable)]
pub struct SweepDeadlineReminders;

#[job]
impl SweepDeadlineReminders {
    pub async fn handle(self) -> laravel::Result<()> {
        sweeps::sweep_deadline_reminders(laravel::now().timestamp()).await?;
        Ok(())
    }
}
