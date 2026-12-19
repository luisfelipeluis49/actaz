use laravel::container::Inject;
use laravel::queue::{Queueable, job};

use crate::services::webhooks_outbound::{WebhookTransport, WebhookTransportOverride, process_due_deliveries};

#[derive(Queueable)]
pub struct DeliverOutboundWebhooks;

#[job(name = "webhooks.outbound.deliver", tries = 1)]
impl DeliverOutboundWebhooks {
    pub async fn handle(
        self,
        transport: Inject<dyn WebhookTransport>,
        override_transport: Inject<WebhookTransportOverride>,
    ) -> laravel::Result<()> {
        let active_override = override_transport.get();
        let active: &dyn WebhookTransport = active_override.as_deref().unwrap_or_else(|| &*transport);
        let processed = process_due_deliveries(active, 50).await?;
        tracing::info!(processed, "outbound webhook delivery sweep finished");
        Ok(())
    }
}
