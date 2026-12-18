use crate::common::agents::{app_with_gemini, setup_firm_and_admin};
use crate::common::pii_support::enable_erp_ai;
use app::models::Firm;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
    TokenUsage, ToolCall,
};
use laravel::model::update;
use std::collections::VecDeque;
use std::sync::Mutex;

mod access;
mod audit;
mod citations;
mod concurrency;
mod erasure;
mod plan;
mod proposals;
mod rotation;
mod runs;
mod sealed;
mod structural_guard;
mod tools;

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
        Box::pin(async move { next.unwrap_or_else(default_completion) })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

fn default_completion() -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: "Resposta padrão [sem fonte vinculada]".to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(10),
            output_tokens: Some(20),
            thought_tokens: None,
            total_tokens: Some(30),
        }),
        request_id: Some("req-default".to_string()),
        continuation: None,
    })
}

fn completion(
    content: &str,
    tool_calls: Vec<ToolCall>,
    total_tokens: u64,
    req_id: &str,
) -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls,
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

/// Turns off auto-run (the default behaviour for #53) so runs pause for plan approval.
async fn disable_auto_run(firm: &mut Firm) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}
