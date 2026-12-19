//! Processes queued WhatsApp webhook events for a firm (#61, ADR 0060).

use std::sync::Arc;

use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::{Gemini, Whatsapp as WhatsappConfig};
use crate::models::WhatsappConnection;
use crate::services::agent_runtime::RuntimeLlmOverride;
use crate::services::agents::LlmProvider;
use crate::services::agents::gemini::GeminiTransport;
use crate::services::pii_redaction::factory;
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
            let Some(client) =
                whatsapp_client(firm_id, &whatsapp_config, &override_whatsapp, whatsapp_transport).await?
            else {
                return Ok(());
            };

            let llm_provider: Option<Arc<dyn LlmProvider>> = if override_llm.0.is_some() || gemini.is_configured() {
                factory::resolve(override_llm.0.as_ref(), &gemini, gemini_transport.into())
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

/// The firm's WhatsApp client: an injected override, the live Meta client when its connection is up, or the fake
/// client when Meta is not the configured provider. `None` when Meta is configured but the connection is unusable.
async fn whatsapp_client(
    firm_id: i64,
    whatsapp_config: &Section<WhatsappConfig>,
    override_whatsapp: &Inject<WhatsappClientOverride>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
) -> laravel::Result<Option<Arc<dyn WhatsappClient>>> {
    if let Some(custom) = &override_whatsapp.0 {
        return Ok(Some(Arc::clone(custom)));
    }
    if !whatsapp_config.is_meta_provider() {
        let fake: Arc<dyn WhatsappClient> = Arc::new(FakeWhatsappClient::default());
        return Ok(Some(fake));
    }
    let Some(conn) = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    if conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty() {
        return Ok(None);
    }
    let meta: Arc<dyn WhatsappClient> = Arc::new(MetaWhatsappClient::new(
        &whatsapp_config.graph_base_url,
        conn.phone_number_id,
        conn.access_token_encrypted.as_str(),
        conn.verify_token_encrypted.as_str(),
        whatsapp_transport.into(),
    ));
    Ok(Some(meta))
}
