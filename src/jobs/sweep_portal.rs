use laravel::queue::{Queueable, job};

use crate::services::portal;

#[derive(Queueable)]
pub struct SweepPortal;

#[job(name = "portal.sweep", tries = 1)]
impl SweepPortal {
    pub async fn handle(self) -> laravel::Result<()> {
        let _ = portal::sweep_expired().await?;
        Ok(())
    }
}
