use laravel::queue::{Queueable, job};

use crate::services::lgpd_requests;

#[derive(Queueable)]
pub struct GenerateLgpdExport {
    pub firm_id: i64,
    pub request_id: i64,
}

#[job(name = "lgpd.export.generate", tries = 3)]
impl GenerateLgpdExport {
    pub async fn handle(self) -> laravel::Result<()> {
        lgpd_requests::export::process_export_job(self.firm_id, self.request_id).await
    }
}
