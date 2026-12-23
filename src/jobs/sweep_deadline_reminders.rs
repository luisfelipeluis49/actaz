use laravel::queue::{Queueable, job};

use crate::services::notifications::sweeps;

#[derive(Default, Queueable)]
pub struct SweepDeadlineReminders;

#[job(name = "app::jobs::sweep_deadline_reminders::SweepDeadlineReminders")]
impl SweepDeadlineReminders {
    pub async fn handle(self) -> laravel::Result<()> {
        sweeps::sweep_deadline_reminders(laravel::now().timestamp()).await?;
        Ok(())
    }
}
