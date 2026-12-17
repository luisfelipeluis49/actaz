use super::*;

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn run_subtask_attempt<'a>(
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
pub(super) fn run_subtask<'a>(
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
pub(super) async fn mark_subtask_running(subtask: &mut AgentSubtask) -> laravel::Result<()> {
    update!(subtask {
        status: SUBTASK_STATUS_RUNNING.to_string(),
        started_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

#[inline(never)]
pub(super) async fn mark_subtask_done(
    subtask: &mut AgentSubtask,
    output: String,
    steps_used: i32,
    subtask_tokens: i64,
) {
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
pub(super) fn mark_subtask_failed(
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

pub(super) fn failed_subtask_outcome(subtask_id: i64, agent_type: SubagentType, reason: String) -> SubtaskOutcome {
    SubtaskOutcome {
        subtask_id,
        agent_type,
        succeeded: false,
        text: reason,
        citations: Vec::new(),
    }
}
