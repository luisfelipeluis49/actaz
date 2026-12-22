use super::*;

const RUN_INTERRUPTED: &str = "Execução interrompida.";

/// Everything one subagent run needs besides its own subtask row and routing context.
pub(super) struct SubtaskEnv<'a> {
    pub(super) provider: &'a dyn LlmProvider,
    pub(super) user: &'a User,
    pub(super) run: &'a AgentRun,
    pub(super) agent_type: SubagentType,
    pub(super) linked_case_id: Option<i64>,
    pub(super) allow_proposals: bool,
    pub(super) budgets: &'a RuntimeBudgets,
    pub(super) connector_transport: Option<Arc<dyn crate::services::connectors::ConnectorTransport>>,
    pub(super) run_tokens_used: &'a AtomicU64,
    pub(super) deadline: Instant,
}

#[derive(Default)]
struct StepTotals {
    steps: i32,
    tokens: u64,
}

/// What every step of one attempt needs to call the model.
struct StepCtx<'a> {
    subtask_id: i64,
    decision: &'a RoutingDecision,
    purpose_str: &'a str,
    can_escalate: bool,
}

/// Why an attempt ended without an outcome.
struct AttemptStop {
    should_escalate: bool,
    reason: String,
}

impl AttemptStop {
    fn fatal(reason: impl Into<String>) -> Self {
        Self {
            should_escalate: false,
            reason: reason.into(),
        }
    }

    fn escalatable(should_escalate: bool, reason: &str) -> Self {
        Self {
            should_escalate,
            reason: reason.to_string(),
        }
    }
}

#[inline(never)]
fn run_subtask_attempt<'a>(
    env: &'a SubtaskEnv<'a>,
    subtask_id: i64,
    user_prompt: &'a str,
    decision: &'a RoutingDecision,
    purpose_str: &'a str,
    can_escalate: bool,
) -> Pin<Box<dyn Future<Output = AttemptResult> + Send + 'a>> {
    Box::pin(async move {
        let mut totals = StepTotals::default();
        let step = StepCtx {
            subtask_id,
            decision,
            purpose_str,
            can_escalate,
        };
        let steps = attempt_steps(env, &step, user_prompt, &mut totals);
        let (outcome, should_escalate, failure_reason) = match Box::pin(steps).await {
            Ok(outcome) => (Some(outcome), false, String::new()),
            Err(stop) => (None, stop.should_escalate, stop.reason),
        };
        AttemptResult {
            outcome,
            should_escalate,
            failure_reason,
            steps_used: totals.steps,
            tokens_used: totals.tokens,
        }
    })
}

fn initial_turns(env: &SubtaskEnv<'_>, user_prompt: &str) -> Vec<AgentTurn> {
    vec![
        AgentTurn::Message(AgentMessage::text(MessageRole::System, env.agent_type.system_prompt())),
        AgentTurn::Message(AgentMessage::text(MessageRole::User, user_prompt.to_string())),
    ]
}

fn available_tools(env: &SubtaskEnv<'_>) -> Vec<crate::services::agents::ToolDefinition> {
    if env.allow_proposals {
        tool_definitions_for(env.agent_type)
    } else {
        read_only_tool_definitions_for(env.agent_type)
    }
}

/// The tool-use loop of one attempt: LLM call, then tool calls, until a final answer or a limit.
async fn attempt_steps(
    env: &SubtaskEnv<'_>,
    step: &StepCtx<'_>,
    user_prompt: &str,
    totals: &mut StepTotals,
) -> Result<SubtaskOutcome, AttemptStop> {
    let (subtask_id, can_escalate) = (step.subtask_id, step.can_escalate);
    let mut turns = initial_turns(env, user_prompt);
    let tools = available_tools(env);
    let mut citations = Vec::new();
    for n in 0..env.budgets.max_tool_steps {
        let completion = next_completion(env, step, &turns, &tools).await?;
        totals.tokens += completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
        totals.steps += 1;

        if completion.tool_calls.is_empty() {
            return final_outcome(env, subtask_id, completion, citations, can_escalate);
        }
        if n + 1 >= env.budgets.max_tool_steps {
            break;
        }
        let calls = completion.tool_calls.clone();
        turns.push(assistant_tool_turn(completion));
        run_tools_until_deadline(env, subtask_id, &calls, &mut turns, &mut citations).await?;
    }
    Err(AttemptStop::escalatable(
        can_escalate,
        "Limite de passos de ferramentas atingido.",
    ))
}

/// One model call within the remaining token and time budget.
async fn next_completion(
    env: &SubtaskEnv<'_>,
    step: &StepCtx<'_>,
    turns: &[AgentTurn],
    tools: &[crate::services::agents::ToolDefinition],
) -> Result<AgentCompletion, AttemptStop> {
    let remaining = attempt_remaining(env)?;
    Box::pin(ensure_run_active(env)).await.map_err(AttemptStop::fatal)?;
    let llm = call_subtask_llm(
        env.provider,
        env.run,
        step.subtask_id,
        step.decision,
        step.purpose_str,
        turns.to_vec(),
        tools.to_vec(),
        remaining,
        env.run_tokens_used,
        step.can_escalate,
    );
    llm.await
        .map_err(|f| AttemptStop::escalatable(f.should_escalate, &f.reason))
}

/// Ends the attempt, without a retry, once the run was stopped or timed out.
pub(super) async fn ensure_run_active(env: &SubtaskEnv<'_>) -> Result<(), String> {
    match is_running(env.run).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(RUN_INTERRUPTED.to_string()),
        Err(err) => Err(format!("Erro interno: {err}")),
    }
}

fn attempt_remaining(env: &SubtaskEnv<'_>) -> Result<Duration, AttemptStop> {
    if env.run_tokens_used.load(Ordering::Relaxed) >= env.budgets.token_budget {
        return Err(AttemptStop::fatal("Orçamento de tokens excedido."));
    }
    env.deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(|| AttemptStop::fatal("Tempo limite excedido."))
}

fn final_outcome(
    env: &SubtaskEnv<'_>,
    subtask_id: i64,
    completion: AgentCompletion,
    citations: Vec<ToolCitation>,
    can_escalate: bool,
) -> Result<SubtaskOutcome, AttemptStop> {
    if completion.content.trim().is_empty() {
        return Err(AttemptStop::escalatable(can_escalate, "Resposta vazia do provedor."));
    }
    Ok(SubtaskOutcome {
        subtask_id,
        agent_type: env.agent_type,
        succeeded: true,
        text: completion.content,
        citations,
    })
}

fn assistant_tool_turn(completion: AgentCompletion) -> AgentTurn {
    let continuation = completion.continuation.unwrap_or_else(|| ProviderContinuation {
        provider: completion.provider.clone(),
        model: completion.model.clone(),
        opaque: Vec::new(),
    });
    AgentTurn::AssistantToolCalls {
        content: completion.content,
        calls: completion.tool_calls,
        continuation,
    }
}

async fn run_tools_until_deadline(
    env: &SubtaskEnv<'_>,
    subtask_id: i64,
    calls: &[crate::services::agents::ToolCall],
    turns: &mut Vec<AgentTurn>,
    citations: &mut Vec<ToolCitation>,
) -> Result<(), AttemptStop> {
    let exec = run_tool_calls(env, subtask_id, calls, turns, citations);
    match tokio::time::timeout_at(env.deadline.into(), exec).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(failure_reason)) => Err(AttemptStop::fatal(failure_reason)),
        Err(_) => Err(AttemptStop::fatal("timeout")),
    }
}

#[inline(never)]
pub(super) fn run_subtask<'a>(
    env: SubtaskEnv<'a>,
    subtask: AgentSubtask,
    objective: &'a str,
    routing: &'a RunRoutingContext,
) -> Pin<Box<dyn Future<Output = SubtaskOutcome> + Send + 'a>> {
    Box::pin(async move {
        if let Err(reason) = Box::pin(mark_subtask_running(&subtask)).await {
            return failed_subtask_outcome(subtask.id, env.agent_type, reason);
        }
        let user_prompt = subtask_user_prompt(&env, objective);
        let mut totals = StepTotals::default();
        let attempts = run_attempts(&env, subtask.id, &user_prompt, routing, &mut totals);
        match Box::pin(attempts).await {
            Ok(outcome) => {
                let (steps, tokens) = (totals.steps, totals.tokens as i64);
                Box::pin(mark_subtask_done(&subtask, outcome.text.clone(), steps, tokens)).await;
                outcome
            }
            Err(reason) => mark_subtask_failed(subtask, env.agent_type, &reason, totals.steps, totals.tokens).await,
        }
    })
}

/// The objective, after the ids of the case and the contact the run is linked to.
fn subtask_user_prompt(env: &SubtaskEnv<'_>, objective: &str) -> String {
    let context: String = [
        env.linked_case_id
            .map(|id| format!("Processo vinculado (legal_case_id): {id}\n")),
        env.run
            .contact_id
            .map(|id| format!("Contato vinculado (contact_id): {id}\n")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if context.is_empty() {
        return objective.to_string();
    }
    format!("{context}Objetivo: {objective}")
}

/// Runs the first attempt and, when it asks for it, one retry on a stronger tier. `Err` carries the
/// last failure reason.
async fn run_attempts(
    env: &SubtaskEnv<'_>,
    subtask_id: i64,
    user_prompt: &str,
    routing: &RunRoutingContext,
    totals: &mut StepTotals,
) -> Result<SubtaskOutcome, String> {
    let purpose = RoutingPurpose::Subagente(env.agent_type);
    let purpose_str = purpose.as_str();
    let mut prev_tier: Option<ModelTier> = None;
    let mut last_failure_reason = String::from("Falha na execução da subtarefa.");

    for retry_count in 0..=1usize {
        let features = stage_features(routing, user_prompt.len(), false, retry_count);
        let usage_now = live_usage(&routing.usage, env.run_tokens_used);
        let decision = agent_routing::select(&purpose, &features, &routing.firm_settings, &usage_now)
            .map_err(|blocked| blocked.pt_br_message().to_string())?;
        if retry_count == 1 && prev_tier == Some(decision.tier) {
            break;
        }
        prev_tier = Some(decision.tier);

        let attempt = run_subtask_attempt(env, subtask_id, user_prompt, &decision, &purpose_str, retry_count == 0);
        let result = attempt.await;
        totals.tokens += result.tokens_used;
        totals.steps += result.steps_used;
        if let Some(outcome) = result.outcome {
            return Ok(outcome);
        }
        last_failure_reason = result.failure_reason;
        if !result.should_escalate {
            break;
        }
    }
    Err(last_failure_reason)
}

/// The subtask while nobody closed it: stopping a run also closes its open subtasks.
fn while_open(subtask: &AgentSubtask) -> db::Builder<AgentSubtask> {
    AgentSubtask::query().filter(
        AgentSubtask::firm_id.eq(subtask.firm_id)
            & AgentSubtask::id.eq(subtask.id)
            & AgentSubtask::status.is_in([SUBTASK_STATUS_QUEUED, SUBTASK_STATUS_RUNNING]),
    )
}

#[inline(never)]
async fn mark_subtask_running(subtask: &AgentSubtask) -> Result<(), String> {
    let claimed = update!(while_open(subtask) {
        status: SUBTASK_STATUS_RUNNING.to_string(),
        started_at: Some(laravel::now().timestamp()),
    })
    .await;
    match claimed {
        Ok(0) => Err(RUN_INTERRUPTED.to_string()),
        Ok(_) => Ok(()),
        Err(err) => Err(format!("Erro interno: {err}")),
    }
}

#[inline(never)]
async fn mark_subtask_done(subtask: &AgentSubtask, output: String, steps_used: i32, subtask_tokens: i64) {
    let _ = update!(while_open(subtask) {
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
    subtask: AgentSubtask,
    agent_type: SubagentType,
    reason: &str,
    steps_used: i32,
    subtask_tokens: u64,
) -> Pin<Box<dyn Future<Output = SubtaskOutcome> + Send>> {
    let reason = reason.to_string();
    Box::pin(async move {
        let _ = update!(while_open(&subtask) {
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
