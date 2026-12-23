//! Scheduled delivery worker for `collection_outbox` (#437, ADR 0040, ADR 0057).

use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::services::finance_collection;
use crate::services::whatsapp::{WhatsappTransport, WhatsappTransportOverride};

const DEFAULT_BATCH_SIZE: i64 = 50;

#[derive(Queueable)]
pub struct DeliverCollectionOutbox {
    pub limit: i64,
}

impl Default for DeliverCollectionOutbox {
    fn default() -> Self {
        Self {
            limit: DEFAULT_BATCH_SIZE,
        }
    }
}

#[job(name = "finance.collection_outbox.deliver", tries = 1)]
impl DeliverCollectionOutbox {
    pub async fn handle(
        self,
        whatsapp_config: Section<WhatsappConfig>,
        whatsapp_transport: Inject<dyn WhatsappTransport>,
        override_transport: Inject<WhatsappTransportOverride>,
    ) -> laravel::Result<()> {
        let limit = self.limit.clamp(1, 200);
        Box::pin(async move {
            let transport = override_transport
                .0
                .clone()
                .unwrap_or_else(|| whatsapp_transport.into());
            let report = finance_collection::deliver_batch(limit, &whatsapp_config, transport).await?;
            tracing::info!(
                expired = report.expired,
                claimed = report.claimed,
                email_enqueued = report.email_enqueued,
                whatsapp_sent = report.whatsapp_sent,
                deferred = report.deferred,
                cancelled = report.cancelled,
                retried = report.retried,
                failed = report.failed,
                unconfirmed = report.unconfirmed,
                "collection outbox delivery finished"
            );
            Ok(())
        })
        .await
    }
}
