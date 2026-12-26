//! Parallel agent runtime: orchestrator, bounded concurrent subagents, and cited synthesiser (#52, ADR 0048).

use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::{create, update};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Semaphore;

use crate::config::services::Gemini;
use crate::models::agent_runtime::{
    PROPOSAL_STATUS_APPROVED, PROPOSAL_STATUS_REJECTED, RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_COMPLETED,
    RUN_STATUS_FAILED, RUN_STATUS_PARTIAL, RUN_STATUS_QUEUED, RUN_STATUS_RUNNING, SUBTASK_STATUS_DONE,
    SUBTASK_STATUS_FAILED, SUBTASK_STATUS_QUEUED, SUBTASK_STATUS_RUNNING,
};
use crate::models::{
    AgentMessageRecord, AgentPlanRevision, AgentProposal, AgentRun, AgentRunAttachment, AgentSubtask, Firm, User,
    VaultDocument,
};
use crate::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, PromptComplexity, RoutingDecision, RoutingFeatures, RoutingPurpose,
    UserRoutingMode,
};
use crate::services::agent_run_control;
use crate::services::agents::{
    AgentCompletion, AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, JOB_CALL_BUDGET,
    LlmError, LlmProvider, MessageRole, ModelTier, ProviderContinuation,
};
use crate::services::rag::content_part_for_bytes;
use crate::services::vault;
use crate::support::lenient_encrypted::from_outside;

use super::case_context::{CaseAccess, resolve_case};
use super::registry::SubagentType;
use super::tools::{
    ToolCitation, ToolExecutionOutput, execute_tool_with_mode_and_connector, read_only_tool_definitions_for,
    tool_definitions_for,
};
use super::workflows::{ensure_draft_disclaimer, workflow_spec_from_opt};

mod attachments;
mod citations;
mod lifecycle;
mod messages;
mod orchestrator;
mod subtask;
mod subtask_llm;
mod synthesis;

use attachments::*;
pub use citations::*;
use lifecycle::*;
use messages::*;
use orchestrator::*;
use subtask::*;
use subtask_llm::*;
use synthesis::*;

const MAX_INLINE_RAW_BYTES: usize = 15 * 1024 * 1024;

pub const MAX_SUBTASKS: usize = 4;

pub const MAX_TOOL_STEPS: usize = 8;

pub const MAX_TOOL_CALLS_PER_COMPLETION: usize = 8;

pub const MAX_CONCURRENT_SUBAGENTS: usize = 4;

/// One pass of a run. Its job is stopped after two minutes (ADR 0046 has all the limits in one table).
pub const DEFAULT_RUN_TIMEOUT: Duration = Duration::from_secs(100);

/// What one model call of a run may write. The thoughts count too, and alone they can use up the provider's default.
const CALL_OUTPUT_TOKENS: u32 = 8192;

pub const DEFAULT_TOKEN_BUDGET: u64 = 100_000;

#[derive(Clone, Debug)]
pub struct RuntimeBudgets {
    pub max_subtasks: usize,
    pub max_tool_steps: usize,
    pub max_concurrent_subtasks: usize,
    pub run_timeout: Duration,
    pub token_budget: u64,
}

impl Default for RuntimeBudgets {
    fn default() -> Self {
        Self {
            max_subtasks: MAX_SUBTASKS,
            max_tool_steps: MAX_TOOL_STEPS,
            max_concurrent_subtasks: MAX_CONCURRENT_SUBAGENTS,
            run_timeout: DEFAULT_RUN_TIMEOUT,
            token_budget: DEFAULT_TOKEN_BUDGET,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubtaskPlan {
    pub agent_type: SubagentType,
    pub objective: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoredCitations {
    pub citations: Vec<ToolCitation>,
    pub has_uncited_claims: bool,
    #[serde(default)]
    pub fabricated_citations: Vec<String>,
}

#[derive(Deserialize)]
struct RawPlan {
    subtasks: Vec<RawSubtask>,
}

#[derive(Deserialize)]
struct RawSubtask {
    agent_type: String,
    objective: String,
}

struct SubtaskOutcome {
    agent_type: SubagentType,
    succeeded: bool,
    text: String,
    citations: Vec<ToolCitation>,
}

struct PreparedPlan {
    subtasks: Vec<SubtaskPlan>,
    allow_proposals: bool,
}

type OrchestratedRun = (LoadedAttachments, Vec<(AgentSubtask, SubtaskPlan)>, bool);

struct SubtaskLlmFailure {
    should_escalate: bool,
    reason: String,
}

#[derive(Clone)]
struct RunRoutingContext {
    firm_settings: FirmRoutingSettings,
    usage: FirmMonthlyUsage,
    user_mode: Option<UserRoutingMode>,
    is_read_only: bool,
    classified_complexity: Option<PromptComplexity>,
}

pub async fn execute_run(provider: &dyn LlmProvider, user: &User, run: AgentRun) -> laravel::Result<AgentRun> {
    execute_run_with_budgets(provider, user, run, RuntimeBudgets::default()).await
}

pub fn execute_run_with_budgets<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: AgentRun,
    budgets: RuntimeBudgets,
) -> Pin<Box<dyn Future<Output = laravel::Result<AgentRun>> + Send + 'a>> {
    Box::pin(execute_run_with_budgets_and_connector(
        provider, user, run, budgets, None,
    ))
}

pub fn execute_run_with_connector<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: AgentRun,
    connector_transport: Arc<dyn crate::services::connectors::ConnectorTransport>,
) -> Pin<Box<dyn Future<Output = laravel::Result<AgentRun>> + Send + 'a>> {
    Box::pin(execute_run_with_budgets_and_connector(
        provider,
        user,
        run,
        RuntimeBudgets::default(),
        Some(connector_transport),
    ))
}

#[inline(never)]
async fn load_routing_context(firm_id: i64, routing_mode: &str) -> laravel::Result<RunRoutingContext> {
    let firm = Firm::find(firm_id).await?;
    let firm_settings = firm.as_ref().map(FirmRoutingSettings::from_firm).unwrap_or_default();
    let usage = FirmMonthlyUsage::load(firm_id).await?;
    let auto_run_read_only = firm
        .as_ref()
        .and_then(|f| f.public_site_identity.as_ref())
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only);
    Ok(RunRoutingContext {
        firm_settings,
        usage,
        user_mode: UserRoutingMode::from_str_name(routing_mode),
        is_read_only: auto_run_read_only,
        classified_complexity: None,
    })
}

#[inline(never)]
fn execute_run_with_budgets_and_connector<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    mut run: AgentRun,
    mut budgets: RuntimeBudgets,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
) -> Pin<Box<dyn Future<Output = laravel::Result<AgentRun>> + Send + 'a>> {
    Box::pin(async move {
        if run.token_budget > 0 && budgets.token_budget == DEFAULT_TOKEN_BUDGET {
            budgets.token_budget = run.token_budget as u64;
        }
        let prompt = run.prompt_encrypted.read("agent_runs", run.id);
        let prompt = prompt.ok().flatten().cloned().unwrap_or_default();
        let scope = RunScope {
            provider,
            user,
            budgets: &budgets,
            tokens_used: Arc::new(AtomicU64::new(run.tokens_used.max(0) as u64)),
            deadline: Instant::now() + budgets.run_timeout,
            prompt: &prompt,
            linked_case_id: run.legal_case_id,
        };
        let Some((mut routing, orchestrated)) = scope.start(&mut run).await? else {
            return Ok(run);
        };
        let (attachments, subtasks, allow_proposals) = orchestrated;
        routing.is_read_only = !allow_proposals;
        let outcomes = scope
            .run_subtasks(&run, connector_transport, allow_proposals, subtasks, &routing)
            .await;
        scope.finish(run, &outcomes, &attachments, &routing).await
    })
}

/// Inputs every phase of one run shares.
struct RunScope<'a> {
    provider: &'a dyn LlmProvider,
    user: &'a User,
    budgets: &'a RuntimeBudgets,
    tokens_used: Arc<AtomicU64>,
    deadline: Instant,
    prompt: &'a str,
    linked_case_id: Option<i64>,
}

impl<'a> RunScope<'a> {
    /// Loads routing, persists the start, loads attachments and plans; `None` when the run ended early.
    async fn start(&self, run: &mut AgentRun) -> laravel::Result<Option<(RunRoutingContext, OrchestratedRun)>> {
        let mut routing = load_routing_context(run.firm_id, &run.routing_mode).await?;
        let orchestrated = Box::pin(prepare_and_orchestrate(
            self.provider,
            self.user,
            run,
            self.prompt,
            self.linked_case_id,
            self.budgets,
            &mut routing,
            &self.tokens_used,
            self.deadline,
        ))
        .await?;
        Ok(orchestrated.map(|orchestrated| (routing, orchestrated)))
    }

    /// Synthesises the answer from the subtask outcomes and stores the final run state.
    async fn finish(
        &self,
        run: AgentRun,
        outcomes: &[SubtaskOutcome],
        attachments: &LoadedAttachments,
        routing: &RunRoutingContext,
    ) -> laravel::Result<AgentRun> {
        Box::pin(synthesize_and_finish(
            self.provider,
            run,
            self.prompt,
            outcomes,
            attachments,
            self.budgets,
            routing,
            &self.tokens_used,
            self.deadline,
        ))
        .await
    }

    /// Runs every planned subtask concurrently and waits for all of them.
    async fn run_subtasks(
        &self,
        run: &AgentRun,
        connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
        allow_proposals: bool,
        subtasks: Vec<(AgentSubtask, SubtaskPlan)>,
        routing: &RunRoutingContext,
    ) -> Vec<SubtaskOutcome> {
        let base = SubtaskBase {
            provider: self.provider,
            user: self.user,
            run,
            linked_case_id: self.linked_case_id,
            allow_proposals,
            budgets: self.budgets,
            connector_transport,
            tokens_used: &self.tokens_used,
            // The last quarter of the time belongs to the final answer.
            deadline: self.deadline - self.budgets.run_timeout / 4,
        };
        join_all(subtask_futures(&base, subtasks, routing)).await
    }
}

/// Run-wide inputs shared by every subagent of a run.
struct SubtaskBase<'a> {
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: &'a AgentRun,
    linked_case_id: Option<i64>,
    allow_proposals: bool,
    budgets: &'a RuntimeBudgets,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
    tokens_used: &'a Arc<AtomicU64>,
    deadline: Instant,
}

type SubtaskFuture<'a> = Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + 'a>>;

/// One future per subtask, bounded by a shared semaphore of `max_concurrent_subtasks` permits.
fn subtask_futures<'a>(
    base: &'a SubtaskBase<'a>,
    subtasks: Vec<(AgentSubtask, SubtaskPlan)>,
    routing: &'a RunRoutingContext,
) -> Vec<SubtaskFuture<'a>> {
    let semaphore = Arc::new(Semaphore::new(base.budgets.max_concurrent_subtasks.max(1)));
    subtasks
        .into_iter()
        .map(|(subtask, item)| {
            let semaphore = semaphore.clone();
            let env = SubtaskEnv {
                provider: base.provider,
                user: base.user,
                run: base.run,
                agent_type: item.agent_type,
                linked_case_id: base.linked_case_id,
                allow_proposals: base.allow_proposals,
                budgets: base.budgets,
                connector_transport: base.connector_transport.clone(),
                run_tokens_used: base.tokens_used,
                deadline: base.deadline,
            };
            Box::pin(async move {
                let _permit = semaphore.acquire().await.expect("semaphore open");
                run_subtask(env, subtask, &item.objective, routing).await
            }) as SubtaskFuture<'a>
        })
        .collect()
}
