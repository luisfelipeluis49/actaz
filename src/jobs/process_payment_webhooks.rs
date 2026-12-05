//! Processes the durable payment webhook inbox. Provider payloads and identifiers are never logged.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::config::site::Site;
use crate::services::payments::{AsaasProvider, configured_test_provider, process_webhook_inbox};

#[derive(Queueable)]
pub struct ProcessPaymentWebhooks;

#[job(name = "payments.webhooks.process", tries = 1)]
impl ProcessPaymentWebhooks {
    pub async fn handle(self, config: Section<Site>) -> laravel::Result<()> {
        let processed = if config.uses_fake_payment_provider() {
            process_webhook_inbox(configured_test_provider(), 50).await?
        } else {
            process_webhook_inbox(&AsaasProvider, 50).await?
        };
        tracing::info!(processed, "payment webhook inbox sweep finished");
        Ok(())
    }
}
