use laravel::queue::{Queueable, job};

use crate::services::whatsapp::retention;

#[derive(Queueable)]
pub struct SweepWhatsapp;

#[job(name = "whatsapp.sweep", tries = 1)]
impl SweepWhatsapp {
    pub async fn handle(self) -> laravel::Result<()> {
        let _ = retention::sweep_expired().await?;
        Ok(())
    }
}
