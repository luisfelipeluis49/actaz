use super::*;

pub(super) struct AttemptResult {
    pub(super) outcome: Option<SubtaskOutcome>,
    pub(super) should_escalate: bool,
    pub(super) failure_reason: String,
    pub(super) steps_used: i32,
    pub(super) tokens_used: u64,
}

/// What the person reads on a step that failed at the provider, by the run's error code. When all steps failed with
/// the same text, the run ends with that code.
pub(super) const PROVIDER_REASONS: [(&str, &str); 3] = [
    (
        "provider_unavailable",
        "O serviço de IA está sobrecarregado ou fora do ar no momento.",
    ),
    (
        "provider_account",
        "A conta do serviço de IA precisa de atenção do administrador.",
    ),
    (
        "provider_error",
        "O serviço de IA não deu uma resposta que possa ser usada.",
    ),
];

pub(super) const OUT_OF_TIME: &str = "Tempo limite excedido.";

impl SubtaskLlmFailure {
    fn provider(err: &LlmError, can_escalate: bool) -> Self {
        let unusable = matches!(
            err,
            LlmError::InvalidResponse | LlmError::InvalidToolCalls | LlmError::Incomplete
        );
        let code = err.run_error_code();
        let known = PROVIDER_REASONS.iter().find(|(known, _)| *known == code);
        Self {
            should_escalate: can_escalate && unusable,
            reason: known.map_or(OUT_OF_TIME, |(_, reason)| reason).to_string(),
        }
    }

    fn timeout() -> Self {
        Self {
            should_escalate: false,
            reason: OUT_OF_TIME.to_string(),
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
        let request = CompletionRequest {
            tier: decision.tier,
            turns,
            tools,
            options: CompletionOptions::default(),
        };
        let request = in_run(request, remaining);
        let ctx = subagent_ctx(run, subtask_id, purpose_str, decision);
        let call_started = Instant::now();
        let outcome = Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await;
        let latency_ms = call_started.elapsed().as_millis() as i64;
        let (finish_reason, failure) = match outcome {
            Ok(Ok(completion)) => {
                let recorded = Box::pin(ctx.record_completion(&completion, latency_ms, run_tokens_used)).await;
                recorded.map_err(SubtaskLlmFailure::persistence)?;
                return completion
                    .whole()
                    .map_err(|err| SubtaskLlmFailure::provider(&err, can_escalate));
            }
            Ok(Err(err)) => (err.word(), SubtaskLlmFailure::provider(&err, can_escalate)),
            Err(_) => ("timeout", SubtaskLlmFailure::timeout()),
        };
        let _ = Box::pin(ctx.record_failure(latency_ms, finish_reason)).await;
        Err(failure)
    })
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
