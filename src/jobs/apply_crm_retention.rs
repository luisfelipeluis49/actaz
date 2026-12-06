use laravel::queue::{Queueable, job};

use crate::services::{crm_retention, retention};

#[derive(Queueable)]
pub struct ApplyCrmRetention;

#[job(name = "crm.retention.apply", tries = 1)]
impl ApplyCrmRetention {
    pub async fn handle(self) -> laravel::Result<()> {
        let contacts_processed = crm_retention::sweep(retention::today()?).await?;
        tracing::info!(contacts_processed, "CRM retention run finished");
        Ok(())
    }
}
