use super::*;

pub(super) struct AttemptResult {
    pub(super) outcome: Option<SubtaskOutcome>,
    pub(super) should_escalate: bool,
    pub(super) failure_reason: String,
    pub(super) steps_used: i32,
    pub(super) tokens_used: u64,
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
pub(super) fn run_tool_calls<'a>(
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
