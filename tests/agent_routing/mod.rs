use crate::common::agents::{app_with_gemini, setup_firm_and_admin};
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, PublicSiteIdentity, WebsiteTransferMechanism};
use app::models::{Firm, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ModelTier,
    TokenUsage,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;

mod audit;
mod provider_failures;
mod rules;
mod runtime;
mod structural_guard;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        let tier = request.tier;
        Box::pin(async move { next.unwrap_or_else(|| default_completion(tier)) })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn default_completion(tier: ModelTier) -> Result<AgentCompletion, LlmError> {
    let model = match tier {
        ModelTier::Fast => "fake-fast-v1",
        ModelTier::Balanced => "fake-balanced-v1",
        ModelTier::Reasoning => "fake-reasoning-v1",
    };
    Ok(AgentCompletion {
        content: "Resposta padrão [sem fonte vinculada]".to_string(),
        provider: "fake".to_string(),
        model: model.to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(15),
            output_tokens: Some(25),
            thought_tokens: None,
            total_tokens: Some(40),
        }),
        request_id: Some("req-default".to_string()),
        continuation: None,
    })
}

fn ok_completion(content: &str, model: &str, total_tokens: u64, req_id: &str) -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: model.to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(total_tokens / 2),
            output_tokens: Some(total_tokens - total_tokens / 2),
            thought_tokens: None,
            total_tokens: Some(total_tokens),
        }),
        request_id: Some(req_id.to_string()),
        continuation: None,
    })
}

async fn enable_erp_ai_for_firm(firm: &mut Firm, admin: &User, auto_run_read_only: bool) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    identity.erp_ai_auto_run_read_only = auto_run_read_only;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Applies `change` to the firm's public site identity and saves it.
async fn set_identity(firm: &mut Firm, change: impl FnOnce(&mut PublicSiteIdentity)) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    change(&mut identity);
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Swaps in a scripted provider answering with `responses` in order.
fn swap_scripted(
    app: &Application,
    responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>,
) -> Arc<ScriptedProvider> {
    let scripted = Arc::new(ScriptedProvider::new(responses));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));
    scripted
}

/// Starts an agent session with `body` as the request payload.
async fn post_agent_session(app: &Application, user: &User, body: serde_json::Value) -> laravel::testing::TestResponse {
    Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(user)
            .json(body)
            .header("x-inertia", "true")
            .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
            .into_future(),
    )
    .await
}

fn orchestrator_plan(
    model: &str,
    objective: &str,
    total_tokens: u64,
    req_id: &str,
) -> Result<AgentCompletion, LlmError> {
    let plan = json!({ "subtasks": [{ "agent_type": "processo", "objective": objective }] });
    ok_completion(&plan.to_string(), model, total_tokens, req_id)
}
