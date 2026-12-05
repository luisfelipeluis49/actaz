//! Processes the durable payment webhook inbox. Provider payloads and identifiers are never logged.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::config::site::Site;
use crate::services::payments::{
    AsaasProvider, configured_test_provider, process_pending_cancellations, process_webhook_inbox,
};

#[derive(Queueable)]
pub struct ProcessPaymentWebhooks;

#[job(name = "payments.webhooks.process", tries = 1)]
impl ProcessPaymentWebhooks {
    pub async fn handle(self, config: Section<Site>) -> laravel::Result<()> {
        let (processed, cancelled) = if config.uses_fake_payment_provider() {
            let provider = configured_test_provider();
            (
                process_webhook_inbox(provider, 50).await?,
                process_pending_cancellations(provider, 50).await?,
            )
        } else {
            let provider = AsaasProvider;
            (
                process_webhook_inbox(&provider, 50).await?,
                process_pending_cancellations(&provider, 50).await?,
            )
        };
        tracing::info!(processed, cancelled, "payment webhook and cancellation sweep finished");
        Ok(())
    }
}
