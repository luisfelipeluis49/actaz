//! Processes queued WhatsApp webhook events for a firm (#61, ADR 0060).

use std::sync::Arc;

use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::{Gemini, Whatsapp as WhatsappConfig};
use crate::models::WhatsappConnection;
use crate::services::agent_runtime::RuntimeLlmOverride;
use crate::services::agents::LlmProvider;
use crate::services::agents::gemini::{GeminiProvider, GeminiTransport};
use crate::services::whatsapp::{
    FakeWhatsappClient, MetaWhatsappClient, WhatsappClient, WhatsappClientOverride, WhatsappTransport, webhook,
};

#[derive(Queueable)]
pub struct ProcessWhatsappWebhook {
    pub firm_id: i64,
}

#[job(name = "whatsapp.webhooks.process", tries = 3)]
impl ProcessWhatsappWebhook {
    pub async fn handle(
        self,
        gemini: Section<Gemini>,
        whatsapp_config: Section<WhatsappConfig>,
        gemini_transport: Inject<dyn GeminiTransport>,
        whatsapp_transport: Inject<dyn WhatsappTransport>,
        override_llm: Inject<RuntimeLlmOverride>,
        override_whatsapp: Inject<WhatsappClientOverride>,
    ) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        Box::pin(async move {
            let client: Arc<dyn WhatsappClient> = if let Some(custom) = &override_whatsapp.0 {
                Arc::clone(custom)
            } else if whatsapp_config.is_meta_provider() {
                let Some(conn) = WhatsappConnection::query()
                    .filter(WhatsappConnection::firm_id.eq(firm_id))
                    .first()
                    .await?
                else {
                    return Ok(());
                };
                if conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty() {
                    return Ok(());
                }
                Arc::new(MetaWhatsappClient::new(
                    &whatsapp_config.graph_base_url,
                    conn.phone_number_id,
                    conn.access_token_encrypted.as_str(),
                    conn.verify_token_encrypted.as_str(),
                    whatsapp_transport.into(),
                ))
            } else {
                Arc::new(FakeWhatsappClient::default())
            };

            let llm_provider: Option<Arc<dyn LlmProvider>> = if let Some(custom) = &override_llm.0 {
                Some(Arc::clone(custom))
            } else if gemini.is_configured() {
                gemini
                    .api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .map(|api_key| {
                        Arc::new(GeminiProvider::with_transport(
                            api_key,
                            [gemini.fast_model(), gemini.balanced_model(), gemini.reasoning_model()],
                            gemini.fallback_models(),
                            gemini.embedding_model(),
                            gemini_transport.into(),
                        )) as Arc<dyn LlmProvider>
                    })
            } else {
                None
            };

            let processed = webhook::process_pending_for_firm(firm_id, &client, &gemini, llm_provider.as_ref()).await?;
            tracing::info!(firm_id, processed, "whatsapp webhook batch processed");
            Ok(())
        })
        .await
    }
}
