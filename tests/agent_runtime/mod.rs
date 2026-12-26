use crate::common::agents::{app_with_gemini, setup_firm_and_admin};
use crate::common::pii_support::enable_erp_ai;
use app::models::{AgentRun, AgentSession, Firm, FirmUser, Permission, ProfilePermission, User};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError,
    LlmProvider, MessageRole, TokenUsage, ToolCall,
};
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::model::{create, update};
use laravel::time::civil;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Mutex;

mod access;
mod audit;
mod availability;
mod catalog;
mod citations;
mod civil_counts;
mod closing_answer;
mod concurrency;
mod contact_context;
mod erasure;
mod interruption;
mod json_answers;
mod late_results;
mod listing_citations;
mod panel;
mod plan;
mod proposals;
mod record_links;
mod rotation;
mod run_access;
mod run_control;
mod run_creation;
mod runs;
mod sealed;
mod seed;
mod structural_guard;
mod tools;
mod unreadable;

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

/// The system prompt of the first system message, which identifies the agent role.
fn system_prompt(request: &CompletionRequest) -> &str {
    request
        .turns
        .iter()
        .find_map(|t| match t {
            AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

fn has_tool_result(request: &CompletionRequest) -> bool {
    request.turns.iter().any(|t| matches!(t, AgentTurn::ToolResult { .. }))
}

fn case_tool_call(id: &str, name: &str, case_id: i64) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments: json!({ "legal_case_id": case_id }),
    }
}

/// A 15 business-day procedural deadline triggered by a publication on 2026-12-01.
fn procedural_deadline_request() -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::Publication,
        trigger_date: civil::date(2026, 12, 1),
        length: 15,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::default(),
        soft_offset_days: 2,
        alternate_trigger: None,
        recess: None,
    }
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

/// Grants `agentes.usar` to the profile the user has in the firm.
async fn grant_agent_use(firm_id: i64, user: &User) -> laravel::Result<()> {
    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(user.id))
        .first()
        .await?
        .expect("membership");
    create!(ProfilePermission {
        profile_id: membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;
    Ok(())
}

/// A queued run of the session for `user_id` on the case.
async fn queued_run(
    session: &AgentSession,
    user_id: i64,
    case_id: i64,
    (prompt, token_budget): (&str, i64),
) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        firm_id: session.firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: Some(case_id),
        status: "queued".to_string(),
        prompt_encrypted: prompt.to_string(),
        token_budget: token_budget,
        tokens_used: 0,
    })
    .await
}
