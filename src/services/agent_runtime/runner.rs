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
    RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_COMPLETED, RUN_STATUS_FAILED, RUN_STATUS_PARTIAL, RUN_STATUS_QUEUED,
    RUN_STATUS_RUNNING, SUBTASK_STATUS_DONE, SUBTASK_STATUS_FAILED, SUBTASK_STATUS_QUEUED, SUBTASK_STATUS_RUNNING,
};
use crate::models::{
    AgentMessageRecord, AgentPlanRevision, AgentRun, AgentRunAttachment, AgentSubtask, Firm, User, VaultDocument,
};
use crate::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, PromptComplexity, RoutingDecision, RoutingFeatures, RoutingPurpose,
    UserRoutingMode,
};
use crate::services::agents::{
    AgentCompletion, AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, LlmError, LlmProvider,
    MessageRole, ModelTier, ProviderContinuation,
};
use crate::services::rag::content_part_for_bytes;
use crate::services::vault;

use super::case_context::{CaseAccess, resolve_case};
use super::registry::SubagentType;
use super::tools::{
    ToolCitation, execute_tool_with_mode_and_connector, read_only_tool_definitions_for, tool_definitions_for,
};

const MAX_INLINE_RAW_BYTES: usize = 15 * 1024 * 1024;

pub const MAX_SUBTASKS: usize = 4;
pub const MAX_TOOL_STEPS: usize = 8;
pub const MAX_TOOL_CALLS_PER_COMPLETION: usize = 8;
pub const MAX_CONCURRENT_SUBAGENTS: usize = 4;
pub const DEFAULT_RUN_TIMEOUT: Duration = Duration::from_secs(60);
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
    subtask_id: i64,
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
        let deadline = Instant::now() + budgets.run_timeout;
        let tokens_used = Arc::new(AtomicU64::new(run.tokens_used.max(0) as u64));
        let prompt = run.prompt_encrypted.as_str().to_string();
        let linked_case_id = run.legal_case_id;

        let mut routing = load_routing_context(run.firm_id, &run.routing_mode).await?;

        let Some((attachments, subtasks, allow_proposals)) = Box::pin(prepare_and_orchestrate(
            provider,
            user,
            &mut run,
            &prompt,
            linked_case_id,
            &budgets,
            &mut routing,
            &tokens_used,
            deadline,
        ))
        .await?
        else {
            return Ok(run);
        };
        routing.is_read_only = !allow_proposals;
        let semaphore = Arc::new(Semaphore::new(budgets.max_concurrent_subtasks.max(1)));
        let futures: Vec<Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + '_>>> = subtasks
            .into_iter()
            .map(|(subtask, item)| {
                let permit_sem = semaphore.clone();
                let tokens = tokens_used.clone();
                let b = budgets.clone();
                let ct = connector_transport.clone();
                let r_ctx = routing.clone();
                let run_ref = &run;
                Box::pin(async move {
                    let _permit = permit_sem.acquire().await.expect("semaphore open");
                    run_subtask(
                        provider,
                        user,
                        run_ref,
                        subtask,
                        item.agent_type,
                        &item.objective,
                        linked_case_id,
                        allow_proposals,
                        &b,
                        &r_ctx,
                        ct,
                        &tokens,
                        deadline,
                    )
                    .await
                }) as Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + '_>>
            })
            .collect();

        let outcomes = join_all(futures).await;

        Box::pin(synthesize_and_finish(
            provider,
            run,
            &prompt,
            &outcomes,
            &attachments,
            &budgets,
            &routing,
            &tokens_used,
            deadline,
        ))
        .await
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn prepare_and_orchestrate<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: &'a mut AgentRun,
    prompt: &'a str,
    linked_case_id: Option<i64>,
    budgets: &'a RuntimeBudgets,
    routing: &'a mut RunRoutingContext,
    tokens_used: &'a Arc<AtomicU64>,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<Option<OrchestratedRun>>> + Send + 'a>> {
    Box::pin(async move {
        if !Box::pin(persist_run_start(run)).await? {
            return Ok(None);
        }

        let attachments = match Box::pin(load_run_attachments(user, run)).await {
            Ok(loaded) => loaded,
            Err(code) => {
                mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
        };

        let Some(prepared) = Box::pin(prepare_plan(
            provider,
            run,
            prompt,
            linked_case_id,
            &attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await?
        else {
            return Ok(None);
        };

        let allow_proposals = prepared.allow_proposals;
        let plan = prepared.subtasks;
        let mut subtasks = Vec::with_capacity(plan.len());
        for item in &plan {
            let subtask = create!(AgentSubtask {
                firm_id: run.firm_id,
                run_id: run.id,
                agent_type: item.agent_type.as_str().to_string(),
                status: SUBTASK_STATUS_QUEUED.to_string(),
                objective_encrypted: item.objective.clone(),
                steps_used: 0,
                tokens_used: 0,
            })
            .await?;
            subtasks.push((subtask, item.clone()));
        }

        Ok(Some((attachments, subtasks, allow_proposals)))
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn synthesize_and_finish<'a>(
    provider: &'a dyn LlmProvider,
    mut run: AgentRun,
    prompt: &'a str,
    outcomes: &'a [SubtaskOutcome],
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a RunRoutingContext,
    tokens_used: &'a Arc<AtomicU64>,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<AgentRun>> + Send + 'a>> {
    Box::pin(async move {
        let any_succeeded = outcomes.iter().any(|o| o.succeeded);
        let any_failed = outcomes.iter().any(|o| !o.succeeded);

        if !any_succeeded {
            let error_code = if Instant::now() >= deadline || outcomes.iter().any(|o| o.text == "timeout") {
                "timeout"
            } else {
                "all_subtasks_failed"
            };
            return Box::pin(fail_run(run, error_code, tokens_used.load(Ordering::Relaxed))).await;
        }

        let mut all_citations = Vec::new();
        for outcome in outcomes {
            all_citations.extend(outcome.citations.clone());
        }

        let synthesis = match Box::pin(run_synthesiser(
            provider,
            &run,
            prompt,
            outcomes,
            attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await
        {
            Ok(text) => text,
            Err(code) => {
                return Box::pin(fail_run(run, &code, tokens_used.load(Ordering::Relaxed))).await;
            }
        };

        let stored_citations = extract_citations(&synthesis, &all_citations);
        let citations_json = serde_json::to_string(&stored_citations).unwrap_or_else(|_| "{}".to_string());
        let final_status = if any_failed {
            RUN_STATUS_PARTIAL
        } else {
            RUN_STATUS_COMPLETED
        };

        Box::pin(persist_run_completion(
            &mut run,
            final_status,
            synthesis,
            citations_json,
            tokens_used.load(Ordering::Relaxed) as i64,
        ))
        .await?;

        Ok(run)
    })
}

#[allow(clippy::too_many_arguments)]
fn prepare_plan<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a mut AgentRun,
    prompt: &'a str,
    linked_case_id: Option<i64>,
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a mut RunRoutingContext,
    tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<Option<PreparedPlan>>> + Send + 'a>> {
    Box::pin(async move {
        if run.plan_approved_at.is_some() {
            let Some(raw_plan) = run.plan_json_encrypted.as_deref() else {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            };
            let Ok(parsed) = serde_json::from_str::<Vec<SubtaskPlan>>(raw_plan) else {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            };
            if parsed.is_empty() || parsed.len() > budgets.max_subtasks {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
            return Ok(Some(PreparedPlan {
                subtasks: parsed,
                allow_proposals: !run.plan_auto_approved,
            }));
        }

        let plan = match Box::pin(run_orchestrator(
            provider,
            run,
            prompt,
            linked_case_id,
            attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await
        {
            Ok(plan) => plan,
            Err(code) => {
                mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
        };

        let plan_json = serde_json::to_string(&plan).unwrap_or_else(|_| "[]".to_string());
        let next_revision = run.plan_revision + 1;

        create!(AgentPlanRevision {
            firm_id: run.firm_id,
            run_id: run.id,
            user_id: run.user_id,
            revision: next_revision,
            action: "planned".to_string(),
            before_plan_encrypted: None::<String>,
            after_plan_encrypted: plan_json.clone(),
            created_at: laravel::now().timestamp(),
        })
        .await?;

        if !firm_auto_run_read_only(run.firm_id).await? {
            update!(run {
                status: RUN_STATUS_AWAITING_APPROVAL.to_string(),
                plan_json_encrypted: Some(plan_json),
                plan_revision: next_revision,
                tokens_used: tokens_used.load(Ordering::Relaxed) as i64,
            })
            .await?;
            return Ok(None);
        }

        let approved_at = laravel::now().timestamp();
        update!(run {
            plan_json_encrypted: Some(plan_json),
            plan_revision: next_revision,
            plan_approved_by_id: Some(run.user_id),
            plan_approved_at: Some(approved_at),
            plan_auto_approved: true,
        })
        .await?;
        Ok(Some(PreparedPlan {
            subtasks: plan,
            allow_proposals: false,
        }))
    })
}

#[inline(never)]
async fn persist_run_start(run: &mut AgentRun) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let claimed = db::query!(
        "UPDATE agent_runs
         SET status = {RUN_STATUS_RUNNING},
             started_at = COALESCE(started_at, {now}),
             updated_at = {now}
         WHERE firm_id = {run.firm_id} AND id = {run.id} AND status = {RUN_STATUS_QUEUED}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if claimed.is_none() {
        return Ok(false);
    }
    run.status = RUN_STATUS_RUNNING.to_string();
    if run.started_at.is_none() {
        run.started_at = Some(now);
    }
    Ok(true)
}

#[inline(never)]
async fn persist_run_completion(
    run: &mut AgentRun,
    final_status: &str,
    synthesis: String,
    citations_json: String,
    tokens_used: i64,
) -> laravel::Result<()> {
    update!(run {
        status: final_status.to_string(),
        answer_encrypted: Some(synthesis),
        citations_json_encrypted: Some(citations_json),
        tokens_used: tokens_used,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

async fn mark_run_failed(run: &mut AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<()> {
    update!(run {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        tokens_used: total_tokens as i64,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

async fn firm_auto_run_read_only(firm_id: i64) -> laravel::Result<bool> {
    let firm = Firm::find(firm_id).await?;
    Ok(firm
        .and_then(|f| f.public_site_identity)
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only))
}

#[inline(never)]
async fn fail_run(mut run: AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<AgentRun> {
    update!(run {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        tokens_used: total_tokens as i64,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(run)
}

#[derive(Serialize)]
struct AttachmentAudit {
    vault_document_id: i64,
    mime_type: String,
    size_bytes: i64,
}

struct LoadedAttachments {
    parts: Vec<ContentPart>,
    audit_json: Option<String>,
}

#[inline(never)]
async fn load_run_attachments(user: &User, run: &AgentRun) -> Result<LoadedAttachments, String> {
    let rows = AgentRunAttachment::query()
        .filter(AgentRunAttachment::firm_id.eq(run.firm_id) & AgentRunAttachment::run_id.eq(run.id))
        .order_by(AgentRunAttachment::id.asc())
        .get()
        .await
        .map_err(|_| "persistence_error".to_string())?;
    if rows.is_empty() {
        return Ok(LoadedAttachments {
            parts: Vec::new(),
            audit_json: None,
        });
    }

    if let Some(case_id) = run.legal_case_id {
        match resolve_case(user, run.firm_id, case_id).await {
            Ok(CaseAccess::Open(_)) => {}
            Ok(CaseAccess::Sealed { .. } | CaseAccess::NotFound) => {
                return Err("sealed_attachment_blocked".to_string());
            }
            Err(_) => return Err("persistence_error".to_string()),
        }
    }

    let mut parts = Vec::with_capacity(rows.len());
    let mut audits = Vec::with_capacity(rows.len());
    let mut total_bytes = 0_usize;

    for row in rows {
        let doc = VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(run.firm_id)
                    & VaultDocument::id.eq(row.vault_document_id)
                    & VaultDocument::deleted_at.is_null()
                    & VaultDocument::erased_at.is_null(),
            )
            .first()
            .await
            .map_err(|_| "persistence_error".to_string())?
            .ok_or_else(|| "attachment_not_found".to_string())?;

        if let Some(case_id) = doc.legal_case_id {
            match resolve_case(user, run.firm_id, case_id).await {
                Ok(CaseAccess::Open(_)) => {}
                Ok(CaseAccess::Sealed { .. } | CaseAccess::NotFound) => {
                    return Err("sealed_attachment_blocked".to_string());
                }
                Err(_) => return Err("persistence_error".to_string()),
            }
        }

        total_bytes = total_bytes.saturating_add(usize::try_from(doc.size_bytes).unwrap_or(usize::MAX));
        if total_bytes > MAX_INLINE_RAW_BYTES {
            return Err("attachment_limit_exceeded".to_string());
        }

        let bytes = vault::contents(&doc)
            .await
            .map_err(|_| "persistence_error".to_string())?;
        let _ = vault::record_download(user.id, &doc).await;
        let part =
            content_part_for_bytes(&doc.mime_type, &bytes).ok_or_else(|| "unsupported_attachment".to_string())?;
        parts.push(part);
        audits.push(AttachmentAudit {
            vault_document_id: doc.id,
            mime_type: doc.mime_type,
            size_bytes: doc.size_bytes,
        });
    }

    let audit_json = serde_json::to_string(&audits).ok();
    Ok(LoadedAttachments { parts, audit_json })
}

fn build_user_message(text: String, attachment_parts: &[ContentPart]) -> AgentMessage {
    if attachment_parts.is_empty() {
        AgentMessage::text(MessageRole::User, text)
    } else {
        let mut parts = Vec::with_capacity(attachment_parts.len() + 1);
        parts.push(ContentPart::Text { text: text.clone() });
        parts.extend(attachment_parts.iter().cloned());
        AgentMessage {
            role: MessageRole::User,
            content: text,
            parts,
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_orchestrator<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a AgentRun,
    prompt: &'a str,
    linked_case_id: Option<i64>,
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a mut RunRoutingContext,
    tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = Result<Vec<SubtaskPlan>, String>> + Send + 'a>> {
    Box::pin(async move {
        if tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
            return Err("token_budget_exceeded".to_string());
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err("time_budget_exceeded".to_string());
        };

        let has_attachments = !attachments.parts.is_empty();
        if routing.firm_settings.classifier_enabled
            && matches!(routing.user_mode, None | Some(UserRoutingMode::Automatico))
        {
            let usage_now = live_usage(&routing.usage, tokens_used);
            match Box::pin(agent_routing::classify_prompt(
                provider,
                prompt,
                has_attachments,
                &routing.firm_settings,
                &usage_now,
            ))
            .await
            {
                Ok(outcome) => {
                    let fallback_used = did_fallback(outcome.decision.tier, &outcome.completion);
                    let _ = Box::pin(record_agent_message(
                        run.firm_id,
                        run.session_id,
                        run.id,
                        None,
                        "classifier",
                        &RoutingPurpose::Classificador.as_str(),
                        &outcome.decision,
                        fallback_used,
                        outcome.latency_ms,
                        &outcome.completion,
                        None,
                        tokens_used,
                    ))
                    .await;
                    routing.classified_complexity = Some(outcome.complexity);
                }
                Err(failure) => {
                    let finish_reason = if matches!(failure.error, LlmError::Timeout | LlmError::CallBudgetExceeded) {
                        "timeout"
                    } else {
                        "error"
                    };
                    let _ = Box::pin(record_failed_agent_message(
                        run.firm_id,
                        run.session_id,
                        run.id,
                        None,
                        "classifier",
                        &RoutingPurpose::Classificador.as_str(),
                        &failure.decision,
                        failure.latency_ms,
                        finish_reason,
                        None,
                    ))
                    .await;
                }
            }
        }

        let user_msg = match linked_case_id {
            Some(id) => format!("Processo vinculado: ID {id}\nSolicitação: {prompt}"),
            None => format!("Solicitação: {prompt}"),
        };
        let features = RoutingFeatures {
            estimated_input_chars: user_msg.len(),
            has_attachments,
            tool_steps_used: 0,
            retry_count: 0,
            user_mode: routing.user_mode,
            is_read_only: routing.is_read_only,
            classified_complexity: routing.classified_complexity,
            ..Default::default()
        };
        let purpose = RoutingPurpose::Orquestrador;
        let usage_now = live_usage(&routing.usage, tokens_used);
        let decision = agent_routing::select(&purpose, &features, &routing.firm_settings, &usage_now)
            .map_err(|blocked| blocked.error_code().to_string())?;

        let system_prompt = "Você é o orquestrador do Assistente jurídico do ActaZ. Divida a solicitação em 1 a 4 \
        subtarefas paralelas usando apenas os tipos: `processo`, `prazos`, `financeiro`, `documentos`. \
        Responda exclusivamente em JSON válido no formato {\"subtasks\":[{\"agent_type\":\"...\",\"objective\":\"...\"}]}.";

        let request = CompletionRequest {
            tier: decision.tier,
            turns: vec![
                AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
                AgentTurn::Message(build_user_message(user_msg, &attachments.parts)),
            ],
            tools: Vec::new(),
            options: CompletionOptions {
                response_mime_type: Some("application/json".to_string()),
                response_schema: Some(json!({
                    "type": "object",
                    "properties": {
                        "subtasks": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "agent_type": { "type": "string" },
                                    "objective": { "type": "string" }
                                },
                                "required": ["agent_type", "objective"]
                            }
                        }
                    },
                    "required": ["subtasks"]
                })),
                ..Default::default()
            },
        };

        let call_started = Instant::now();
        let completion = match Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await {
            Ok(Ok(c)) => c,
            Ok(Err(_)) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    None,
                    "orchestrator",
                    &purpose.as_str(),
                    &decision,
                    latency_ms,
                    "error",
                    attachments.audit_json.clone(),
                ))
                .await;
                return Err("provider_error".to_string());
            }
            Err(_) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    None,
                    "orchestrator",
                    &purpose.as_str(),
                    &decision,
                    latency_ms,
                    "timeout",
                    attachments.audit_json.clone(),
                ))
                .await;
                return Err("time_budget_exceeded".to_string());
            }
        };
        let latency_ms = call_started.elapsed().as_millis() as i64;
        let fallback_used = did_fallback(decision.tier, &completion);

        Box::pin(record_agent_message(
            run.firm_id,
            run.session_id,
            run.id,
            None,
            "orchestrator",
            &purpose.as_str(),
            &decision,
            fallback_used,
            latency_ms,
            &completion,
            attachments.audit_json.clone(),
            tokens_used,
        ))
        .await
        .map_err(|_| "persistence_error".to_string())?;

        let mut parsed = parse_plan(&completion.content, budgets.max_subtasks);
        if parsed.is_empty() {
            parsed.push(SubtaskPlan {
                agent_type: SubagentType::Processo,
                objective: prompt.to_string(),
            });
        }
        Ok(parsed)
    })
}

fn parse_plan(raw: &str, max_subtasks: usize) -> Vec<SubtaskPlan> {
    let Ok(plan) = serde_json::from_str::<RawPlan>(raw.trim()) else {
        return Vec::new();
    };
    plan.subtasks
        .into_iter()
        .filter_map(|item| {
            let agent_type = SubagentType::from_str_name(&item.agent_type)?;
            let objective = item.objective.trim().to_string();
            if objective.is_empty() {
                return None;
            }
            Some(SubtaskPlan { agent_type, objective })
        })
        .take(max_subtasks.max(1))
        .collect()
}

struct AttemptResult {
    outcome: Option<SubtaskOutcome>,
    should_escalate: bool,
    failure_reason: String,
    steps_used: i32,
    tokens_used: u64,
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn call_subtask_llm<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a AgentRun,
    subtask_id: i64,
    decision: &'a RoutingDecision,
    purpose_str: &'a str,
    turns: Vec<AgentTurn>,
    tools: Vec<crate::services::agents::ToolDefinition>,
    remaining: Duration,
    run_tokens_used: &'a AtomicU64,
    can_escalate: bool,
) -> Pin<Box<dyn Future<Output = Result<AgentCompletion, SubtaskLlmFailure>> + Send + 'a>> {
    Box::pin(async move {
        let request = CompletionRequest {
            tier: decision.tier,
            turns,
            tools,
            options: Default::default(),
        };
        let call_started = Instant::now();
        let completion = match Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await {
            Ok(Ok(c)) => c,
            Ok(Err(err)) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    Some(subtask_id),
                    "subagent",
                    purpose_str,
                    decision,
                    latency_ms,
                    "error",
                    None,
                ))
                .await;
                return Err(SubtaskLlmFailure {
                    should_escalate: can_escalate
                        && matches!(err, LlmError::InvalidResponse | LlmError::InvalidToolCalls),
                    reason: format!("Falha no provedor: {err}"),
                });
            }
            Err(_) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    Some(subtask_id),
                    "subagent",
                    purpose_str,
                    decision,
                    latency_ms,
                    "timeout",
                    None,
                ))
                .await;
                return Err(SubtaskLlmFailure {
                    should_escalate: false,
                    reason: "Tempo limite excedido.".to_string(),
                });
            }
        };
        let latency_ms = call_started.elapsed().as_millis() as i64;
        let fallback_used = did_fallback(decision.tier, &completion);

        if let Err(err) = Box::pin(record_agent_message(
            run.firm_id,
            run.session_id,
            run.id,
            Some(subtask_id),
            "subagent",
            purpose_str,
            decision,
            fallback_used,
            latency_ms,
            &completion,
            None,
            run_tokens_used,
        ))
        .await
        {
            return Err(SubtaskLlmFailure {
                should_escalate: false,
                reason: format!("Erro ao registrar mensagem: {err}"),
            });
        }

        Ok(completion)
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_tool_calls<'a>(
    user: &'a User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    linked_case_id: Option<i64>,
    provider: &'a dyn LlmProvider,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
    calls: &'a [crate::services::agents::ToolCall],
    allow_proposals: bool,
    turns: &'a mut Vec<AgentTurn>,
    citations: &'a mut Vec<ToolCitation>,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        let embedding_model = laravel::config().section::<Gemini>().embedding_model();
        for (idx, call) in calls.iter().enumerate() {
            if idx >= MAX_TOOL_CALLS_PER_COMPLETION {
                turns.push(AgentTurn::ToolResult {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    result: serde_json::json!({
                        "error": "Limite de chamadas de ferramenta por resposta atingido."
                    }),
                });
                continue;
            }
            match Box::pin(execute_tool_with_mode_and_connector(
                user,
                firm_id,
                run_id,
                subtask_id,
                agent_type,
                linked_case_id,
                provider,
                &embedding_model,
                connector_transport.clone(),
                call,
                allow_proposals,
            ))
            .await
            {
                Ok(output) => {
                    citations.extend(output.citations);
                    turns.push(AgentTurn::ToolResult {
                        call_id: call.id.clone(),
                        name: call.name.clone(),
                        result: output.result,
                    });
                }
                Err(err) => {
                    return Err(format!("Erro na ferramenta {}: {err}", call.name));
                }
            }
        }
        Ok(())
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_subtask_attempt<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: &'a AgentRun,
    subtask: &'a mut AgentSubtask,
    agent_type: SubagentType,
    user_prompt: &'a str,
    linked_case_id: Option<i64>,
    allow_proposals: bool,
    budgets: &'a RuntimeBudgets,
    decision: &'a RoutingDecision,
    purpose_str: &'a str,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
    run_tokens_used: &'a AtomicU64,
    deadline: Instant,
    can_escalate: bool,
) -> Pin<Box<dyn Future<Output = AttemptResult> + Send + 'a>> {
    Box::pin(async move {
        let mut turns = vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, agent_type.system_prompt())),
            AgentTurn::Message(AgentMessage::text(MessageRole::User, user_prompt.to_string())),
        ];
        let tools = if allow_proposals {
            tool_definitions_for(agent_type)
        } else {
            read_only_tool_definitions_for(agent_type)
        };
        let mut citations = Vec::new();
        let mut attempt_tokens: u64 = 0;
        let mut attempt_steps: i32 = 0;

        for step in 0..budgets.max_tool_steps {
            if run_tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
                return AttemptResult {
                    outcome: None,
                    should_escalate: false,
                    failure_reason: "Orçamento de tokens excedido.".to_string(),
                    steps_used: attempt_steps,
                    tokens_used: attempt_tokens,
                };
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return AttemptResult {
                    outcome: None,
                    should_escalate: false,
                    failure_reason: "Tempo limite excedido.".to_string(),
                    steps_used: attempt_steps,
                    tokens_used: attempt_tokens,
                };
            };

            let completion = match call_subtask_llm(
                provider,
                run,
                subtask.id,
                decision,
                purpose_str,
                turns.clone(),
                tools.clone(),
                remaining,
                run_tokens_used,
                can_escalate,
            )
            .await
            {
                Ok(c) => c,
                Err(SubtaskLlmFailure {
                    should_escalate,
                    reason,
                }) => {
                    return AttemptResult {
                        outcome: None,
                        should_escalate,
                        failure_reason: reason,
                        steps_used: attempt_steps,
                        tokens_used: attempt_tokens,
                    };
                }
            };

            let added = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
            attempt_tokens += added;
            attempt_steps += 1;

            if completion.tool_calls.is_empty() {
                if completion.content.trim().is_empty() {
                    return AttemptResult {
                        outcome: None,
                        should_escalate: can_escalate,
                        failure_reason: "Resposta vazia do provedor.".to_string(),
                        steps_used: attempt_steps,
                        tokens_used: attempt_tokens,
                    };
                }
                return AttemptResult {
                    outcome: Some(SubtaskOutcome {
                        subtask_id: subtask.id,
                        agent_type,
                        succeeded: true,
                        text: completion.content,
                        citations,
                    }),
                    should_escalate: false,
                    failure_reason: String::new(),
                    steps_used: attempt_steps,
                    tokens_used: attempt_tokens,
                };
            }

            if step + 1 >= budgets.max_tool_steps {
                return AttemptResult {
                    outcome: None,
                    should_escalate: can_escalate,
                    failure_reason: "Limite de passos de ferramentas atingido.".to_string(),
                    steps_used: attempt_steps,
                    tokens_used: attempt_tokens,
                };
            }

            let continuation = completion.continuation.unwrap_or_else(|| ProviderContinuation {
                provider: completion.provider.clone(),
                model: completion.model.clone(),
                opaque: Vec::new(),
            });
            turns.push(AgentTurn::AssistantToolCalls {
                content: completion.content,
                calls: completion.tool_calls.clone(),
                continuation,
            });

            let tool_exec = tokio::time::timeout_at(
                deadline.into(),
                run_tool_calls(
                    user,
                    run.firm_id,
                    run.id,
                    subtask.id,
                    agent_type,
                    linked_case_id,
                    provider,
                    connector_transport.clone(),
                    &completion.tool_calls,
                    allow_proposals,
                    &mut turns,
                    &mut citations,
                ),
            )
            .await;
            match tool_exec {
                Ok(Ok(())) => {}
                Ok(Err(failure_reason)) => {
                    return AttemptResult {
                        outcome: None,
                        should_escalate: false,
                        failure_reason,
                        steps_used: attempt_steps,
                        tokens_used: attempt_tokens,
                    };
                }
                Err(_) => {
                    return AttemptResult {
                        outcome: None,
                        should_escalate: false,
                        failure_reason: "timeout".to_string(),
                        steps_used: attempt_steps,
                        tokens_used: attempt_tokens,
                    };
                }
            }
        }

        AttemptResult {
            outcome: None,
            should_escalate: can_escalate,
            failure_reason: "Limite de passos de ferramentas atingido.".to_string(),
            steps_used: attempt_steps,
            tokens_used: attempt_tokens,
        }
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_subtask<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: &'a AgentRun,
    mut subtask: AgentSubtask,
    agent_type: SubagentType,
    objective: &'a str,
    linked_case_id: Option<i64>,
    allow_proposals: bool,
    budgets: &'a RuntimeBudgets,
    routing: &'a RunRoutingContext,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
    run_tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + 'a>> {
    Box::pin(async move {
        if let Err(err) = Box::pin(mark_subtask_running(&mut subtask)).await {
            return failed_subtask_outcome(subtask.id, agent_type, format!("Erro interno: {err}"));
        }

        let user_prompt = match linked_case_id {
            Some(id) => format!("Processo vinculado (legal_case_id): {id}\nObjetivo: {objective}"),
            None => objective.to_string(),
        };
        let purpose = RoutingPurpose::Subagente(agent_type);
        let purpose_str = purpose.as_str();
        let mut subtask_tokens: u64 = 0;
        let mut total_steps_used: i32 = 0;
        let mut prev_tier: Option<ModelTier> = None;
        let mut last_failure_reason = String::from("Falha na execução da subtarefa.");

        for retry_count in 0..=1usize {
            let features = RoutingFeatures {
                estimated_input_chars: user_prompt.len(),
                has_attachments: false,
                tool_steps_used: 0,
                retry_count,
                user_mode: routing.user_mode,
                is_read_only: routing.is_read_only,
                classified_complexity: routing.classified_complexity,
                ..Default::default()
            };
            let usage_now = live_usage(&routing.usage, run_tokens_used);
            let decision = match agent_routing::select(&purpose, &features, &routing.firm_settings, &usage_now) {
                Ok(d) => d,
                Err(blocked) => {
                    return mark_subtask_failed(
                        subtask,
                        agent_type,
                        blocked.pt_br_message(),
                        total_steps_used,
                        subtask_tokens,
                    )
                    .await;
                }
            };

            if retry_count == 1 && prev_tier == Some(decision.tier) {
                return mark_subtask_failed(
                    subtask,
                    agent_type,
                    &last_failure_reason,
                    total_steps_used,
                    subtask_tokens,
                )
                .await;
            }
            prev_tier = Some(decision.tier);

            let result = run_subtask_attempt(
                provider,
                user,
                run,
                &mut subtask,
                agent_type,
                &user_prompt,
                linked_case_id,
                allow_proposals,
                budgets,
                &decision,
                &purpose_str,
                connector_transport.clone(),
                run_tokens_used,
                deadline,
                retry_count == 0,
            )
            .await;

            subtask_tokens += result.tokens_used;
            total_steps_used += result.steps_used;
            last_failure_reason = result.failure_reason;

            if let Some(outcome) = result.outcome {
                Box::pin(mark_subtask_done(
                    &mut subtask,
                    outcome.text.clone(),
                    total_steps_used,
                    subtask_tokens as i64,
                ))
                .await;
                return outcome;
            }

            if !result.should_escalate {
                break;
            }
        }

        mark_subtask_failed(
            subtask,
            agent_type,
            &last_failure_reason,
            total_steps_used,
            subtask_tokens,
        )
        .await
    })
}

#[inline(never)]
async fn mark_subtask_running(subtask: &mut AgentSubtask) -> laravel::Result<()> {
    update!(subtask {
        status: SUBTASK_STATUS_RUNNING.to_string(),
        started_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

#[inline(never)]
async fn mark_subtask_done(subtask: &mut AgentSubtask, output: String, steps_used: i32, subtask_tokens: i64) {
    let _ = update!(subtask {
        status: SUBTASK_STATUS_DONE.to_string(),
        output_encrypted: Some(output),
        steps_used: steps_used,
        tokens_used: subtask_tokens,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await;
}

#[inline(never)]
fn mark_subtask_failed(
    mut subtask: AgentSubtask,
    agent_type: SubagentType,
    reason: &str,
    steps_used: i32,
    subtask_tokens: u64,
) -> Pin<Box<dyn Future<Output = SubtaskOutcome> + Send>> {
    let reason = reason.to_string();
    Box::pin(async move {
        let _ = update!(subtask {
            status: SUBTASK_STATUS_FAILED.to_string(),
            error_message: Some(reason.clone()),
            steps_used: steps_used,
            tokens_used: subtask_tokens as i64,
            finished_at: Some(laravel::now().timestamp()),
        })
        .await;
        failed_subtask_outcome(subtask.id, agent_type, reason)
    })
}

fn failed_subtask_outcome(subtask_id: i64, agent_type: SubagentType, reason: String) -> SubtaskOutcome {
    SubtaskOutcome {
        subtask_id,
        agent_type,
        succeeded: false,
        text: reason,
        citations: Vec::new(),
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_synthesiser<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a AgentRun,
    prompt: &'a str,
    outcomes: &'a [SubtaskOutcome],
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a RunRoutingContext,
    tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
    Box::pin(async move {
        if tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
            return Err("token_budget_exceeded".to_string());
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err("time_budget_exceeded".to_string());
        };

        let system_prompt = "Você é o sintetizador do Assistente jurídico do ActaZ. Consolide os resultados dos \
        subagentes em uma resposta clara em português do Brasil (pt-BR). \
        REGRAS OBRIGATÓRIAS:\n\
        1. Toda afirmação jurídica ou fática baseada em registros deve citar o identificador entre colchetes \
           exatamente como retornado pelas ferramentas (ex.: `[processo:12]`, `[prazo:34]`, `[publicacao:56]`, \
           `[financeiro:12]`, `[documento:78]`, `[memoria:90]`).\n\
        2. Se fizer qualquer observação jurídica sem registro correspondente, marque explicitamente com `[sem fonte vinculada]`.\n\
        3. Se algum subagente falhou, informe claramente o que está faltando na resposta.\n\
        4. Apenas leia e proponha; nunca execute ou simule protocolamentos, envios ou assinaturas.";

        let mut summary_input = format!("Pergunta do usuário: {prompt}\n\nResultados dos agentes:\n");
        for outcome in outcomes {
            if outcome.succeeded {
                summary_input.push_str(&format!(
                    "- [{} #{}] Concluído:\n{}\n",
                    outcome.agent_type.as_str(),
                    outcome.subtask_id,
                    outcome.text
                ));
            } else {
                summary_input.push_str(&format!(
                    "- [{} #{}] Falhou: {}\n",
                    outcome.agent_type.as_str(),
                    outcome.subtask_id,
                    outcome.text
                ));
            }
        }

        let features = RoutingFeatures {
            estimated_input_chars: summary_input.len(),
            has_attachments: !attachments.parts.is_empty(),
            tool_steps_used: 0,
            retry_count: 0,
            user_mode: routing.user_mode,
            is_read_only: routing.is_read_only,
            classified_complexity: routing.classified_complexity,
            ..Default::default()
        };
        let purpose = RoutingPurpose::Sintetizador;
        let usage_now = live_usage(&routing.usage, tokens_used);
        let decision = agent_routing::select(&purpose, &features, &routing.firm_settings, &usage_now)
            .map_err(|blocked| blocked.error_code().to_string())?;

        let request = CompletionRequest {
            tier: decision.tier,
            turns: vec![
                AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
                AgentTurn::Message(build_user_message(summary_input, &attachments.parts)),
            ],
            tools: Vec::new(),
            options: Default::default(),
        };

        let call_started = Instant::now();
        let completion = match Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await {
            Ok(Ok(c)) => c,
            Ok(Err(_)) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    None,
                    "synthesiser",
                    &purpose.as_str(),
                    &decision,
                    latency_ms,
                    "error",
                    attachments.audit_json.clone(),
                ))
                .await;
                return Err("provider_error".to_string());
            }
            Err(_) => {
                let latency_ms = call_started.elapsed().as_millis() as i64;
                let _ = Box::pin(record_failed_agent_message(
                    run.firm_id,
                    run.session_id,
                    run.id,
                    None,
                    "synthesiser",
                    &purpose.as_str(),
                    &decision,
                    latency_ms,
                    "timeout",
                    attachments.audit_json.clone(),
                ))
                .await;
                return Err("time_budget_exceeded".to_string());
            }
        };
        let latency_ms = call_started.elapsed().as_millis() as i64;
        let fallback_used = did_fallback(decision.tier, &completion);

        Box::pin(record_agent_message(
            run.firm_id,
            run.session_id,
            run.id,
            None,
            "synthesiser",
            &purpose.as_str(),
            &decision,
            fallback_used,
            latency_ms,
            &completion,
            attachments.audit_json.clone(),
            tokens_used,
        ))
        .await
        .map_err(|_| "persistence_error".to_string())?;

        Ok(completion.content)
    })
}

fn live_usage(base: &FirmMonthlyUsage, run_tokens: &AtomicU64) -> FirmMonthlyUsage {
    FirmMonthlyUsage {
        tokens_used: base.tokens_used.saturating_add(run_tokens.load(Ordering::Relaxed)),
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
async fn record_failed_agent_message(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: Option<i64>,
    role: &str,
    routing_purpose: &str,
    decision: &RoutingDecision,
    latency_ms: i64,
    finish_reason: &str,
    attachments_json: Option<String>,
) -> laravel::Result<()> {
    let tier = agent_routing::tier_label(decision.tier).to_string();
    let requested_tier = agent_routing::tier_label(decision.requested_tier).to_string();
    let routing_purpose = routing_purpose.to_string();
    let routing_reason_code = decision.reason_code.to_string();
    let routing_capped = decision.capped;
    let routing_degraded = decision.degraded;
    let routing_escalated = decision.escalated;
    let role = role.to_string();
    let finish_reason = finish_reason.to_string();

    Box::pin(async move {
        create!(AgentMessageRecord {
            firm_id,
            session_id,
            run_id,
            subtask_id,
            role,
            content_encrypted: String::new(),
            provider: None,
            model: None,
            tier: Some(tier),
            requested_tier: Some(requested_tier),
            routing_purpose: Some(routing_purpose),
            routing_reason_code: Some(routing_reason_code),
            routing_capped,
            routing_degraded,
            routing_escalated,
            fallback_used: false,
            finish_reason: Some(finish_reason),
            input_tokens: None,
            output_tokens: None,
            thought_tokens: None,
            total_tokens: None,
            latency_ms: Some(latency_ms),
            request_id: None,
            attachments_json,
            created_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    })
    .await
}

fn did_fallback(chosen_tier: ModelTier, completion: &AgentCompletion) -> bool {
    if completion.provider == "gemini" {
        let config = laravel::config();
        let gemini = config.section::<Gemini>();
        let expected = match chosen_tier {
            ModelTier::Fast => gemini.fast_model(),
            ModelTier::Balanced => gemini.balanced_model(),
            ModelTier::Reasoning => gemini.reasoning_model(),
        };
        return completion.model != expected;
    }
    completion.model.contains("fallback")
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
async fn record_agent_message(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: Option<i64>,
    role: &str,
    routing_purpose: &str,
    decision: &RoutingDecision,
    fallback_used: bool,
    latency_ms: i64,
    completion: &AgentCompletion,
    attachments_json: Option<String>,
    tokens_used: &AtomicU64,
) -> laravel::Result<()> {
    let added = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    tokens_used.fetch_add(added, Ordering::Relaxed);

    let tier = agent_routing::tier_label(decision.tier).to_string();
    let requested_tier = agent_routing::tier_label(decision.requested_tier).to_string();
    let routing_purpose = routing_purpose.to_string();
    let routing_reason_code = decision.reason_code.to_string();
    let routing_capped = decision.capped;
    let routing_degraded = decision.degraded;
    let routing_escalated = decision.escalated;

    Box::pin(async move {
        create!(AgentMessageRecord {
            firm_id,
            session_id,
            run_id,
            subtask_id,
            role: role.to_string(),
            content_encrypted: completion.content.clone(),
            provider: Some(completion.provider.clone()),
            model: Some(completion.model.clone()),
            tier: Some(tier),
            requested_tier: Some(requested_tier),
            routing_purpose: Some(routing_purpose),
            routing_reason_code: Some(routing_reason_code),
            routing_capped,
            routing_degraded,
            routing_escalated,
            fallback_used,
            finish_reason: completion.finish_reason.clone(),
            input_tokens: completion.usage.as_ref().and_then(|u| u.input_tokens).map(|v| v as i64),
            output_tokens: completion
                .usage
                .as_ref()
                .and_then(|u| u.output_tokens)
                .map(|v| v as i64),
            thought_tokens: completion
                .usage
                .as_ref()
                .and_then(|u| u.thought_tokens)
                .map(|v| v as i64),
            total_tokens: completion.usage.as_ref().and_then(|u| u.total_tokens).map(|v| v as i64),
            latency_ms: Some(latency_ms),
            request_id: completion.request_id.clone(),
            attachments_json,
            created_at: laravel::now().timestamp(),
        })
        .await
    })
    .await?;
    Ok(())
}

/// Extracts bracketed `[kind:id]` citation tokens from `answer` and flags any token that
/// was not returned by the run's tools (`valid_refs`).
pub fn find_fabricated_citations(answer: &str, valid_refs: &[String]) -> Vec<String> {
    const PREFIXES: [&str; 6] = [
        "processo:",
        "prazo:",
        "publicacao:",
        "financeiro:",
        "documento:",
        "memoria:",
    ];

    let mut fabricated = Vec::new();
    let mut rest = answer;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find(']') else {
            break;
        };
        let candidate = &rest[..close];
        rest = &rest[close + 1..];

        if let Some(id_part) = PREFIXES.iter().find_map(|prefix| candidate.strip_prefix(prefix))
            && !id_part.is_empty()
            && id_part.bytes().all(|b| b.is_ascii_digit())
            && !valid_refs.iter().any(|r| r == candidate)
            && !fabricated.iter().any(|r| r == candidate)
        {
            fabricated.push(candidate.to_string());
        }
    }
    fabricated.sort();
    fabricated
}

fn extract_citations(answer: &str, available: &[ToolCitation]) -> StoredCitations {
    let mut by_key: HashMap<&str, &ToolCitation> = HashMap::new();
    for item in available {
        by_key.entry(item.ref_key.as_str()).or_insert(item);
    }

    let mut matched = Vec::new();
    let mut valid_refs = Vec::with_capacity(by_key.len());
    for (key, item) in by_key {
        valid_refs.push(key.to_string());
        if answer.contains(&format!("[{key}]")) {
            matched.push((*item).clone());
        }
    }
    matched.sort_by(|a, b| a.ref_key.cmp(&b.ref_key));

    let fabricated_citations = find_fabricated_citations(answer, &valid_refs);
    let has_uncited_claims =
        answer.contains("[sem fonte vinculada]") || (matched.is_empty() && !answer.trim().is_empty());

    StoredCitations {
        citations: matched,
        has_uncited_claims,
        fabricated_citations,
    }
}

async fn join_all<T>(mut futures: Vec<Pin<Box<dyn Future<Output = T> + Send + '_>>>) -> Vec<T> {
    let mut results: Vec<Option<T>> = (0..futures.len()).map(|_| None).collect();
    poll_fn(|cx| {
        let mut pending = false;
        for (idx, fut) in futures.iter_mut().enumerate() {
            if results[idx].is_some() {
                continue;
            }
            match fut.as_mut().poll(cx) {
                Poll::Ready(val) => results[idx] = Some(val),
                Poll::Pending => pending = true,
            }
        }
        if pending { Poll::Pending } else { Poll::Ready(()) }
    })
    .await;
    results.into_iter().map(|r| r.expect("all futures completed")).collect()
}
