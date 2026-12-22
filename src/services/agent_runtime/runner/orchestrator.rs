use super::*;

const ORCHESTRATOR_PROMPT: &str = "Você é o orquestrador do Assistente jurídico do ActaZ. Divida a solicitação em 1 a 4 \
        subtarefas paralelas usando apenas os tipos: \
        `processo` (dados, publicações e processos parados, jurisprudência e legislação), \
        `prazos` (prazos processuais e materiais já calculados pelo sistema), \
        `financeiro` (honorários, despesas, contas a receber e a pagar, cálculos de parcelas e de verbas rescisórias), \
        `documentos` (documentos do Cofre, seus vencimentos, arquivos e rascunhos de peças), \
        `agenda` (compromissos, tarefas, lembretes, audiências, perícias e horas trabalhadas) e \
        `atendimento` (leads, clientes, funil, follow-ups e o registro de conversas com eles). \
        Prefira uma única subtarefa sempre que um tipo bastar. Só divida partes independentes: uma subtarefa não vê o \
        resultado da outra. \
        Escreva cada objetivo curto, concreto e em português, para o próprio usuário ler, sem nomes de tipos nem de \
        ferramentas, como \"Listar os prazos dos próximos 7 dias\". O agente recebe somente o objetivo: inclua nele os \
        nomes, números, datas e horários da solicitação e mantenha expressões como \"amanhã\" ou \"sexta\" como foram \
        escritas. O processo e o contato vinculados já vão junto com o objetivo: chame-os de \"este processo\" e \
        \"este contato\", sem escrever o número de ID. \
        Responda exclusivamente em JSON válido no formato {\"subtasks\":[{\"agent_type\":\"...\",\"objective\":\"...\"}]}.";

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
        stage_remaining(budgets, tokens_used, deadline)?;
        let has_attachments = !attachments.parts.is_empty();
        Box::pin(classify_prompt_stage(
            provider,
            run,
            prompt,
            has_attachments,
            routing,
            tokens_used,
        ))
        .await;

        let system_prompt = orchestrator_system_prompt(run.workflow_key.as_deref());
        let user_msg = orchestrator_user_message(linked_case_id, run.contact_id, prompt);
        let purpose = RoutingPurpose::Orquestrador;
        let decision = select_stage_decision(&purpose, routing, tokens_used, user_msg.len(), has_attachments)?;
        let request = orchestrator_request(decision.tier, system_prompt, user_msg, &attachments.parts);
        let purpose_str = purpose.as_str();
        let ctx = orchestrator_ctx(run, &purpose_str, &decision, attachments);
        let remaining = stage_remaining(budgets, tokens_used, deadline)?;
        let content = complete_stage(provider, &ctx, request, remaining, tokens_used).await?;
        let workflow_key = run.workflow_key.as_deref();
        Ok(plan_or_default(&content, budgets.max_subtasks, prompt, workflow_key))
    })
}

/// The request, after the ids of the case and the contact it is linked to.
fn orchestrator_user_message(linked_case_id: Option<i64>, contact_id: Option<i64>, prompt: &str) -> String {
    let case_line = linked_case_id.map(|id| format!("Processo vinculado: ID {id}\n"));
    let contact_line = contact_id.map(|id| format!("Contato vinculado: ID {id}\n"));
    format!(
        "{}{}Solicitação: {prompt}",
        case_line.unwrap_or_default(),
        contact_line.unwrap_or_default()
    )
}

fn orchestrator_ctx<'a>(
    run: &'a AgentRun,
    purpose: &'a str,
    decision: &'a RoutingDecision,
    attachments: &LoadedAttachments,
) -> MessageCtx<'a> {
    MessageCtx {
        run,
        subtask_id: None,
        role: "orchestrator",
        purpose,
        decision,
        attachments_json: attachments.audit_json.clone(),
    }
}

fn orchestrator_system_prompt(workflow_key: Option<&str>) -> String {
    let Some(spec) = workflow_spec_from_opt(workflow_key) else {
        return ORCHESTRATOR_PROMPT.to_string();
    };
    format!(
        "Você é o orquestrador do Assistente jurídico do ActaZ executando o fluxo versionado '{}' (versão {}). \
         Planeje de 1 a 4 subtarefas usando obrigatoriamente o subagente `{}`. \
         Responda exclusivamente em JSON válido no formato {{\"subtasks\":[{{\"agent_type\":\"{}\",\"objective\":\"...\"}}]}}.\n\
         Diretrizes do fluxo:\n{}",
        spec.label_pt,
        spec.prompt_version,
        spec.subagent_type.as_str(),
        spec.subagent_type.as_str(),
        spec.system_instructions_pt,
    )
}

/// The parsed plan, or a single fallback subtask carrying the whole prompt when the model gave none.
fn plan_or_default(content: &str, max_subtasks: usize, prompt: &str, workflow_key: Option<&str>) -> Vec<SubtaskPlan> {
    let mut parsed = parse_plan(content, max_subtasks, workflow_key);
    if parsed.is_empty() {
        let fallback_agent = workflow_spec_from_opt(workflow_key)
            .map(|spec| spec.subagent_type)
            .unwrap_or(SubagentType::Processo);
        parsed.push(SubtaskPlan {
            agent_type: fallback_agent,
            objective: prompt.to_string(),
        });
    }
    parsed
}

/// Runs the optional prompt classifier; its failure never aborts the run.
async fn classify_prompt_stage(
    provider: &dyn LlmProvider,
    run: &AgentRun,
    prompt: &str,
    has_attachments: bool,
    routing: &mut RunRoutingContext,
    tokens_used: &AtomicU64,
) {
    let enabled = routing.firm_settings.classifier_enabled
        && matches!(routing.user_mode, None | Some(UserRoutingMode::Automatico));
    if !enabled || Box::pin(ensure_stage_active(run)).await.is_err() {
        return;
    }
    let usage_now = live_usage(&routing.usage, tokens_used);
    let classified =
        agent_routing::classify_prompt(provider, prompt, has_attachments, &routing.firm_settings, &usage_now);
    let purpose = RoutingPurpose::Classificador.as_str();
    match Box::pin(classified).await {
        Ok(outcome) => {
            let ctx = classifier_ctx(run, &purpose, &outcome.decision);
            let _ = Box::pin(ctx.record_completion(&outcome.completion, outcome.latency_ms, tokens_used)).await;
            routing.classified_complexity = Some(outcome.complexity);
        }
        Err(failure) => {
            let ctx = classifier_ctx(run, &purpose, &failure.decision);
            let _ = Box::pin(ctx.record_failure(failure.latency_ms, failure.error.word())).await;
        }
    }
}

fn classifier_ctx<'a>(run: &'a AgentRun, purpose: &'a str, decision: &'a RoutingDecision) -> MessageCtx<'a> {
    MessageCtx {
        run,
        subtask_id: None,
        role: "classifier",
        purpose,
        decision,
        attachments_json: None,
    }
}

fn orchestrator_request(
    tier: ModelTier,
    system_prompt: String,
    user_msg: String,
    attachment_parts: &[ContentPart],
) -> CompletionRequest {
    CompletionRequest {
        tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
            AgentTurn::Message(build_user_message(user_msg, attachment_parts)),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(plan_schema()),
            ..Default::default()
        },
    }
}

fn plan_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "subtasks": { "type": "array", "items": subtask_item_schema() }
        },
        "required": ["subtasks"]
    })
}

fn subtask_item_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "agent_type": { "type": "string" },
            "objective": { "type": "string" }
        },
        "required": ["agent_type", "objective"]
    })
}

fn subagent_allowed_for_workflow(agent_type: SubagentType, workflow_key: Option<&str>) -> bool {
    match workflow_key {
        None => !agent_type.is_legal_workflow(),
        Some(key) => workflow_spec_from_opt(Some(key)).is_some_and(|spec| agent_type == spec.subagent_type),
    }
}

fn parse_plan(raw: &str, max_subtasks: usize, workflow_key: Option<&str>) -> Vec<SubtaskPlan> {
    let Ok(plan) = serde_json::from_str::<RawPlan>(raw.trim()) else {
        return Vec::new();
    };
    plan.subtasks
        .into_iter()
        .filter_map(|item| {
            let agent_type = SubagentType::from_str_name(&item.agent_type)?;
            if !subagent_allowed_for_workflow(agent_type, workflow_key) {
                return None;
            }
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
