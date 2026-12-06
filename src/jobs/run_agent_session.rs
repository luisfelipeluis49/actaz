//! Background job for executing an ERP agent runtime run (#52, ADR 0048).

use laravel::config::Section;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::Gemini;
use crate::models::agent_runtime::RUN_STATUS_FAILED;
use crate::models::{AgentRun, Firm, User};
use crate::services::agent_runtime::{RuntimeLlmOverride, effective_erp_ai_enabled, execute_run_with_connector};
use crate::services::agents::gemini::{GeminiProvider, GeminiTransport};
use crate::services::connectors::ConnectorTransport;

#[derive(Queueable)]
pub struct RunAgentSession {
    pub firm_id: i64,
    pub user_id: i64,
    pub run_id: i64,
}

#[job(name = "agent_runtime.run", tries = 1, timeout = 2.minutes())]
impl RunAgentSession {
    pub async fn handle(
        self,
        gemini: Section<Gemini>,
        transport: Inject<dyn GeminiTransport>,
        connector_transport: Inject<dyn ConnectorTransport>,
        override_provider: Inject<RuntimeLlmOverride>,
    ) -> laravel::Result<()> {
        handle_inner(self, gemini, transport, connector_transport, override_provider).await
    }
}

#[inline(never)]
fn handle_inner(
    job: RunAgentSession,
    gemini: Section<Gemini>,
    transport: Inject<dyn GeminiTransport>,
    connector_transport: Inject<dyn ConnectorTransport>,
    override_provider: Inject<RuntimeLlmOverride>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<()>> + Send>> {
    Box::pin(async move {
        let Some(firm) = Firm::find(job.firm_id).await? else {
            return Ok(());
        };
        let Some(user) = User::find(job.user_id).await? else {
            return Ok(());
        };
        let Some(mut run) = AgentRun::query()
            .filter(AgentRun::id.eq(job.run_id) & AgentRun::firm_id.eq(job.firm_id) & AgentRun::user_id.eq(job.user_id))
            .first()
            .await?
        else {
            return Ok(());
        };

        if !effective_erp_ai_enabled(&gemini, Some(&firm)) {
            update!(run {
                status: RUN_STATUS_FAILED.to_string(),
                error_code: Some("ai_disabled".to_string()),
                finished_at: Some(laravel::now().timestamp()),
            })
            .await?;
            return Ok(());
        }

        if let Some(provider) = &override_provider.0 {
            Box::pin(execute_run_with_connector(
                provider.as_ref(),
                &user,
                run,
                connector_transport.into(),
            ))
            .await?;
            return Ok(());
        }

        let Some(api_key) = gemini.api_key.clone() else {
            update!(run {
                status: RUN_STATUS_FAILED.to_string(),
                error_code: Some("ai_disabled".to_string()),
                finished_at: Some(laravel::now().timestamp()),
            })
            .await?;
            return Ok(());
        };
        let provider = GeminiProvider::with_transport(
            api_key,
            [gemini.fast_model(), gemini.balanced_model(), gemini.reasoning_model()],
            gemini.fallback_models(),
            gemini.embedding_model(),
            transport.into(),
        );
        Box::pin(execute_run_with_connector(
            &provider,
            &user,
            run,
            connector_transport.into(),
        ))
        .await?;
        Ok(())
    })
}
