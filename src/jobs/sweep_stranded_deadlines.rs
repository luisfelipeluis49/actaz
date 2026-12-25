use laravel::queue::{Queueable, job};

use crate::services::notifications::sweeps;

/// Deadlines whose responsible person lost access to the case (#519).
#[derive(Default, Queueable)]
pub struct SweepStrandedDeadlines;

#[job(name = "deadlines.sweep_stranded", tries = 1)]
impl SweepStrandedDeadlines {
    pub async fn handle(self) -> laravel::Result<()> {
        sweeps::sweep_stranded_deadlines().await?;
        Ok(())
    }
}
