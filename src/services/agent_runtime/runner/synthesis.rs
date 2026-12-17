use super::*;

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn run_synthesiser<'a>(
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

pub(super) fn live_usage(base: &FirmMonthlyUsage, run_tokens: &AtomicU64) -> FirmMonthlyUsage {
    FirmMonthlyUsage {
        tokens_used: base.tokens_used.saturating_add(run_tokens.load(Ordering::Relaxed)),
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn record_failed_agent_message(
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

pub(super) fn did_fallback(chosen_tier: ModelTier, completion: &AgentCompletion) -> bool {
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
pub(super) async fn record_agent_message(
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
