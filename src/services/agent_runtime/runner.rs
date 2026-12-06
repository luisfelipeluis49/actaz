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
use crate::services::agents::{
    AgentCompletion, AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, LlmProvider,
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

async fn execute_run_with_budgets_and_connector(
    provider: &dyn LlmProvider,
    user: &User,
    mut run: AgentRun,
    budgets: RuntimeBudgets,
    connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
) -> laravel::Result<AgentRun> {
    let deadline = Instant::now() + budgets.run_timeout;
    let tokens_used = Arc::new(AtomicU64::new(run.tokens_used.max(0) as u64));
    let prompt = run.prompt_encrypted.as_str().to_string();
    let linked_case_id = run.legal_case_id;

    let Some((attachments, subtasks, allow_proposals)) = Box::pin(prepare_and_orchestrate(
        provider,
        user,
        &mut run,
        &prompt,
        linked_case_id,
        &budgets,
        &tokens_used,
        deadline,
    ))
    .await?
    else {
        return Ok(run);
    };
    let semaphore = Arc::new(Semaphore::new(budgets.max_concurrent_subtasks.max(1)));
    let futures: Vec<Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + '_>>> = subtasks
        .into_iter()
        .map(|(subtask, item)| {
            let permit_sem = semaphore.clone();
            let tokens = tokens_used.clone();
            let b = budgets.clone();
            let ct = connector_transport.clone();
            let run_ref = &run;
            Box::pin(async move {
                let _permit = permit_sem.acquire().await.expect("semaphore open");
                Box::pin(run_subtask(
                    provider,
                    user,
                    run_ref,
                    subtask,
                    item.agent_type,
                    &item.objective,
                    linked_case_id,
                    allow_proposals,
                    &b,
                    ct,
                    &tokens,
                    deadline,
                ))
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
        &tokens_used,
        deadline,
    ))
    .await
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
async fn prepare_and_orchestrate(
    provider: &dyn LlmProvider,
    user: &User,
    run: &mut AgentRun,
    prompt: &str,
    linked_case_id: Option<i64>,
    budgets: &RuntimeBudgets,
    tokens_used: &Arc<AtomicU64>,
    deadline: Instant,
) -> laravel::Result<Option<(LoadedAttachments, Vec<(AgentSubtask, SubtaskPlan)>, bool)>> {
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
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
async fn synthesize_and_finish(
    provider: &dyn LlmProvider,
    mut run: AgentRun,
    prompt: &str,
    outcomes: &[SubtaskOutcome],
    attachments: &LoadedAttachments,
    budgets: &RuntimeBudgets,
    tokens_used: &Arc<AtomicU64>,
    deadline: Instant,
) -> laravel::Result<AgentRun> {
    let any_succeeded = outcomes.iter().any(|o| o.succeeded);
    let any_failed = outcomes.iter().any(|o| !o.succeeded);

    if !any_succeeded {
        return Box::pin(fail_run(
            run,
            "all_subtasks_failed",
            tokens_used.load(Ordering::Relaxed),
        ))
        .await;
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
}

#[allow(clippy::too_many_arguments)]
async fn prepare_plan(
    provider: &dyn LlmProvider,
    run: &mut AgentRun,
    prompt: &str,
    linked_case_id: Option<i64>,
    attachments: &LoadedAttachments,
    budgets: &RuntimeBudgets,
    tokens_used: &AtomicU64,
    deadline: Instant,
) -> laravel::Result<Option<PreparedPlan>> {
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
async fn run_orchestrator(
    provider: &dyn LlmProvider,
    run: &AgentRun,
    prompt: &str,
    linked_case_id: Option<i64>,
    attachments: &LoadedAttachments,
    budgets: &RuntimeBudgets,
    tokens_used: &AtomicU64,
    deadline: Instant,
) -> Result<Vec<SubtaskPlan>, String> {
    if tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
        return Err("token_budget_exceeded".to_string());
    }
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return Err("time_budget_exceeded".to_string());
    };

    let system_prompt = "Você é o orquestrador do Assistente jurídico do ActaZ. Divida a solicitação em 1 a 4 \
        subtarefas paralelas usando apenas os tipos: `processo`, `prazos`, `financeiro`, `documentos`. \
        Responda exclusivamente em JSON válido no formato {\"subtasks\":[{\"agent_type\":\"...\",\"objective\":\"...\"}]}.";
    let user_msg = match linked_case_id {
        Some(id) => format!("Processo vinculado: ID {id}\nSolicitação: {prompt}"),
        None => format!("Solicitação: {prompt}"),
    };

    let request = CompletionRequest {
        tier: ModelTier::Balanced,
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
        Ok(Err(_)) => return Err("provider_error".to_string()),
        Err(_) => return Err("time_budget_exceeded".to_string()),
    };
    let latency_ms = call_started.elapsed().as_millis() as i64;

    Box::pin(record_agent_message(
        run.firm_id,
        run.session_id,
        run.id,
        None,
        "orchestrator",
        tier_label(request.tier),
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
        let mut turns = vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, agent_type.system_prompt())),
            AgentTurn::Message(AgentMessage::text(MessageRole::User, user_prompt)),
        ];
        let tools = if allow_proposals {
            tool_definitions_for(agent_type)
        } else {
            read_only_tool_definitions_for(agent_type)
        };
        let mut citations = Vec::new();
        let mut subtask_tokens: u64 = 0;

        for step in 0..budgets.max_tool_steps {
            if run_tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
                return mark_subtask_failed(
                    subtask,
                    agent_type,
                    "Orçamento de tokens excedido.",
                    step as i32,
                    subtask_tokens,
                )
                .await;
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return mark_subtask_failed(
                    subtask,
                    agent_type,
                    "Tempo limite excedido.",
                    step as i32,
                    subtask_tokens,
                )
                .await;
            };

            let request = CompletionRequest {
                tier: ModelTier::Fast,
                turns: turns.clone(),
                tools: tools.clone(),
                options: Default::default(),
            };
            let call_started = Instant::now();
            let completion = match Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await {
                Ok(Ok(c)) => c,
                Ok(Err(err)) => {
                    return mark_subtask_failed(
                        subtask,
                        agent_type,
                        &format!("Falha no provedor: {err}"),
                        step as i32,
                        subtask_tokens,
                    )
                    .await;
                }
                Err(_) => {
                    return mark_subtask_failed(
                        subtask,
                        agent_type,
                        "Tempo limite excedido.",
                        step as i32,
                        subtask_tokens,
                    )
                    .await;
                }
            };
            let latency_ms = call_started.elapsed().as_millis() as i64;

            let added = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
            subtask_tokens += added;

            if let Err(err) = Box::pin(record_agent_message(
                run.firm_id,
                run.session_id,
                run.id,
                Some(subtask.id),
                "subagent",
                tier_label(request.tier),
                latency_ms,
                &completion,
                None,
                run_tokens_used,
            ))
            .await
            {
                return mark_subtask_failed(
                    subtask,
                    agent_type,
                    &format!("Erro ao registrar mensagem: {err}"),
                    step as i32 + 1,
                    subtask_tokens,
                )
                .await;
            }

            if completion.tool_calls.is_empty() {
                Box::pin(mark_subtask_done(
                    &mut subtask,
                    completion.content.clone(),
                    (step + 1) as i32,
                    subtask_tokens as i64,
                ))
                .await;
                return SubtaskOutcome {
                    subtask_id: subtask.id,
                    agent_type,
                    succeeded: true,
                    text: completion.content,
                    citations,
                };
            }

            if step + 1 >= budgets.max_tool_steps {
                return mark_subtask_failed(
                    subtask,
                    agent_type,
                    "Limite de passos de ferramentas atingido.",
                    (step + 1) as i32,
                    subtask_tokens,
                )
                .await;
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

            let embedding_model = laravel::config().section::<Gemini>().embedding_model();
            for call in &completion.tool_calls {
                match Box::pin(execute_tool_with_mode_and_connector(
                    user,
                    run.firm_id,
                    run.id,
                    subtask.id,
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
                        return mark_subtask_failed(
                            subtask,
                            agent_type,
                            &format!("Erro na ferramenta {}: {err}", call.name),
                            (step + 1) as i32,
                            subtask_tokens,
                        )
                        .await;
                    }
                }
            }
        }

        mark_subtask_failed(
            subtask,
            agent_type,
            "Limite de passos de ferramentas atingido.",
            budgets.max_tool_steps as i32,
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
async fn run_synthesiser(
    provider: &dyn LlmProvider,
    run: &AgentRun,
    prompt: &str,
    outcomes: &[SubtaskOutcome],
    attachments: &LoadedAttachments,
    budgets: &RuntimeBudgets,
    tokens_used: &AtomicU64,
    deadline: Instant,
) -> Result<String, String> {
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

    let request = CompletionRequest {
        tier: ModelTier::Balanced,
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
        Ok(Err(_)) => return Err("provider_error".to_string()),
        Err(_) => return Err("time_budget_exceeded".to_string()),
    };
    let latency_ms = call_started.elapsed().as_millis() as i64;

    Box::pin(record_agent_message(
        run.firm_id,
        run.session_id,
        run.id,
        None,
        "synthesiser",
        tier_label(request.tier),
        latency_ms,
        &completion,
        attachments.audit_json.clone(),
        tokens_used,
    ))
    .await
    .map_err(|_| "persistence_error".to_string())?;

    Ok(completion.content)
}

const fn tier_label(tier: ModelTier) -> &'static str {
    match tier {
        ModelTier::Fast => "fast",
        ModelTier::Balanced => "balanced",
        ModelTier::Reasoning => "reasoning",
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
async fn record_agent_message(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: Option<i64>,
    role: &str,
    tier: &str,
    latency_ms: i64,
    completion: &AgentCompletion,
    attachments_json: Option<String>,
    tokens_used: &AtomicU64,
) -> laravel::Result<()> {
    let added = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    tokens_used.fetch_add(added, Ordering::Relaxed);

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
            tier: Some(tier.to_string()),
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
