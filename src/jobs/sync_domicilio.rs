//! Daily Domicílio listing for client companies (#82, #81 J2): metadata only, then J4/J5 on pending communications.
//! Off by default (`DOMICILIO_SYNC_ENABLED=false`); even when on, it lists only client companies whose monitoring was
//! turned on after the J1 checklist. Never opens a communication.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::queue::{Queueable, job};

use crate::config::services::Domicilio;
use crate::services::domicilio::DomicilioApi;
use crate::services::domicilio::sync::sync_all;

/// `tries = 1`: the next run re-lists the last two weeks anyway, and a retry would only spend the rate budget again.
#[derive(Queueable, Default)]
pub struct SyncDomicilio {}

#[job(name = "domicilio.sync", tries = 1, timeout = 120.minutes())]
impl SyncDomicilio {
    pub async fn handle(self, config: Section<Domicilio>, api: Inject<dyn DomicilioApi>) -> laravel::Result<()> {
        if !config.sync_enabled {
            return Ok(());
        }
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
        let summary = sync_all(&*api, today).await?;
        tracing::info!(
            clients = summary.clients,
            failed = summary.failed_clients,
            listed = summary.listed,
            new = summary.new,
            deadlines = summary.deadlines,
            alerts = summary.alerts,
            "domicílio sync finished"
        );
        Ok(())
    }
}
