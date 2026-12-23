use laravel::queue::{Queueable, job};

use crate::services::notifications::sweeps;

#[derive(Default, Queueable)]
pub struct SweepHearingReminders;

#[job(name = "app::jobs::sweep_hearing_reminders::SweepHearingReminders")]
impl SweepHearingReminders {
    pub async fn handle(self) -> laravel::Result<()> {
        sweeps::sweep_hearing_reminders(laravel::now().timestamp()).await?;
        Ok(())
    }
}
