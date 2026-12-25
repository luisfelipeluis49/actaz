use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use app::models::{AgentRun, AgentSession, Firm, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError,
    LlmProvider, TokenUsage, ToolCall,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

mod contract_review;
mod gate_and_plan;
mod lgpd_response;
mod publication_summary;

pub(super) fn app_with_workflows_disabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("LEGAL_WORKFLOWS_ENABLED", "false")
        .create()
}

pub(super) fn app_with_workflows_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("LEGAL_WORKFLOWS_ENABLED", "true")
        .create()
}

#[derive(Default)]
pub(super) struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    pub(super) fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    pub(super) fn requests(&self) -> Vec<CompletionRequest> {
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
    completion("Resposta padrão [sem fonte vinculada]", vec![], 20, "wf-default")
}

pub(super) fn completion(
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

pub(super) fn install_provider(app: &Application, provider: Arc<ScriptedProvider>) {
    let trait_obj: Arc<dyn LlmProvider> = provider;
    app.swap(RuntimeLlmOverride(Some(trait_obj)));
}

pub(super) async fn enable_auto_run(firm: &mut Firm) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = true;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

pub(super) async fn latest_session_and_run(firm_id: i64, user_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id) & AgentSession::user_id.eq(user_id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .expect("session created");
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .expect("run created");
    Ok((session, run))
}

pub(super) async fn approve_plan(
    app: &Application,
    actor: &User,
    session_id: i64,
    run_id: i64,
    plan_revision: i64,
) -> laravel::Result<AgentRun> {
    app.post(format!("/erp/juridico/agentes/{session_id}/runs/{run_id}/plan/aprovar"))
        .json(json!({ "plan_revision": plan_revision }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(actor)
        .await
        .assert_redirect();
    let run = AgentRun::find(run_id).await?.expect("approved run");
    Ok(run)
}

pub(super) fn serialized_requests(provider: &ScriptedProvider) -> String {
    provider
        .requests()
        .into_iter()
        .flat_map(|req| req.turns)
        .map(|turn| match turn {
            AgentTurn::Message(msg) => msg.content,
            AgentTurn::ToolResult { result, .. } => result.to_string(),
            AgentTurn::AssistantToolCalls { content, .. } => content,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn third_party_notices_includes_claude_for_legal_apache_2_attribution() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/THIRD_PARTY_NOTICES");
    let contents = std::fs::read_to_string(path).expect("read THIRD_PARTY_NOTICES");
    assert!(contents.contains("anthropics/claude-for-legal"));
    assert!(contents.contains("Apache License"));
    assert!(contents.contains("Version 2.0"));
    assert!(contents.contains("NOTICE"));
}
