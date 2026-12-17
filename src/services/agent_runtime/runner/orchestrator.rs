use super::*;

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn run_orchestrator<'a>(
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

pub(super) fn parse_plan(raw: &str, max_subtasks: usize) -> Vec<SubtaskPlan> {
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

pub(super) async fn join_all<T>(mut futures: Vec<Pin<Box<dyn Future<Output = T> + Send + '_>>>) -> Vec<T> {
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
