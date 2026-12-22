use super::*;

pub(super) struct AttemptResult {
    pub(super) outcome: Option<SubtaskOutcome>,
    pub(super) should_escalate: bool,
    pub(super) failure_reason: String,
    pub(super) steps_used: i32,
    pub(super) tokens_used: u64,
}

impl SubtaskLlmFailure {
    fn provider(err: &LlmError, can_escalate: bool) -> Self {
        Self {
            should_escalate: can_escalate && matches!(err, LlmError::InvalidResponse | LlmError::InvalidToolCalls),
            reason: format!("Falha no provedor: {err}"),
        }
    }

    fn timeout() -> Self {
        Self {
            should_escalate: false,
            reason: "Tempo limite excedido.".to_string(),
        }
    }

    fn persistence(err: laravel::Error) -> Self {
        Self {
            should_escalate: false,
            reason: format!("Erro ao registrar mensagem: {err}"),
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn call_subtask_llm<'a>(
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
        let options = step_options(run, &tools, run_tokens_used);
        let request = CompletionRequest {
            tier: decision.tier,
            turns,
            tools,
            options,
        };
        let ctx = subagent_ctx(run, subtask_id, purpose_str, decision);
        let call_started = Instant::now();
        let outcome = Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await;
        let latency_ms = call_started.elapsed().as_millis() as i64;
        let (finish_reason, failure) = match outcome {
            Ok(Ok(completion)) => {
                let recorded = Box::pin(ctx.record_completion(&completion, latency_ms, run_tokens_used)).await;
                return recorded.map(|()| completion).map_err(SubtaskLlmFailure::persistence);
            }
            Ok(Err(err)) => ("error", SubtaskLlmFailure::provider(&err, can_escalate)),
            Err(_) => ("timeout", SubtaskLlmFailure::timeout()),
        };
        let _ = Box::pin(ctx.record_failure(latency_ms, finish_reason)).await;
        Err(failure)
    })
}

/// How much a step may write. The provider's own default cuts a document draft in the middle, so a step that may propose
/// one gets more room, as far as the run's token budget goes.
fn step_options(
    run: &AgentRun,
    tools: &[crate::services::agents::ToolDefinition],
    run_tokens_used: &AtomicU64,
) -> CompletionOptions {
    const PROVIDER_DEFAULT: u64 = 1024;
    const DRAFT: u64 = 4096;

    if !tools.iter().any(|tool| tool.name == "propose_vault_draft") {
        return CompletionOptions::default();
    }
    let budget = u64::try_from(run.token_budget).unwrap_or_default();
    let left = budget.saturating_sub(run_tokens_used.load(Ordering::Relaxed));
    CompletionOptions {
        max_output_tokens: u32::try_from(left.clamp(PROVIDER_DEFAULT, DRAFT)).ok(),
        ..CompletionOptions::default()
    }
}

fn subagent_ctx<'a>(
    run: &'a AgentRun,
    subtask_id: i64,
    purpose: &'a str,
    decision: &'a RoutingDecision,
) -> MessageCtx<'a> {
    MessageCtx {
        run,
        subtask_id: Some(subtask_id),
        role: "subagent",
        purpose,
        decision,
        attachments_json: None,
    }
}

#[inline(never)]
pub(super) fn run_tool_calls<'a>(
    env: &'a SubtaskEnv<'a>,
    subtask_id: i64,
    calls: &'a [crate::services::agents::ToolCall],
    turns: &'a mut Vec<AgentTurn>,
    citations: &'a mut Vec<ToolCitation>,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        let embedding_model = laravel::config().section::<Gemini>().embedding_model();
        for (idx, call) in calls.iter().enumerate() {
            if idx >= MAX_TOOL_CALLS_PER_COMPLETION {
                turns.push(tool_limit_turn(call));
                continue;
            }
            Box::pin(ensure_run_active(env)).await?;
            let output = Box::pin(execute_one_tool(env, subtask_id, &embedding_model, call))
                .await
                .map_err(|err| format!("Erro na ferramenta {}: {err}", call.name))?;
            citations.extend(output.citations);
            turns.push(tool_result_turn(call, output.result));
        }
        Ok(())
    })
}

async fn execute_one_tool(
    env: &SubtaskEnv<'_>,
    subtask_id: i64,
    embedding_model: &str,
    call: &crate::services::agents::ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool_with_mode_and_connector(
        env.user,
        env.run.firm_id,
        env.run.id,
        env.run.contact_id,
        subtask_id,
        env.agent_type,
        env.linked_case_id,
        env.provider,
        embedding_model,
        env.connector_transport.clone(),
        call,
        env.allow_proposals,
    )
    .await
}

fn tool_limit_turn(call: &crate::services::agents::ToolCall) -> AgentTurn {
    let error = "Limite de chamadas de ferramenta por resposta atingido.";
    tool_result_turn(call, serde_json::json!({ "error": error }))
}

fn tool_result_turn(call: &crate::services::agents::ToolCall, result: serde_json::Value) -> AgentTurn {
    AgentTurn::ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        result,
    }
}
