use super::*;

const SYNTHESISER_PROMPT: &str = "Você é o sintetizador do Assistente jurídico do ActaZ. Consolide os resultados dos \
        subagentes em uma resposta clara em português do Brasil (pt-BR). \
        REGRAS OBRIGATÓRIAS:\n\
        1. Toda afirmação jurídica ou fática baseada em registros deve citar o identificador entre colchetes \
           exatamente como retornado pelas ferramentas (ex.: `[processo:12]`, `[prazo:34]`, `[publicacao:56]`, \
           `[financeiro:12]`, `[documento:78]`, `[memoria:90]`).\n\
        2. Se fizer qualquer observação jurídica sem registro correspondente, marque explicitamente com `[sem fonte vinculada]`.\n\
        3. Se algum subagente falhou, informe claramente o que está faltando na resposta.\n\
        4. Apenas leia e proponha; nunca execute ou simule protocolamentos, envios ou assinaturas.";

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
        let remaining = stage_remaining(budgets, tokens_used, deadline)?;
        let summary_input = summary_input(prompt, outcomes);
        let purpose = RoutingPurpose::Sintetizador;
        let has_attachments = !attachments.parts.is_empty();
        let decision = select_stage_decision(&purpose, routing, tokens_used, summary_input.len(), has_attachments)?;

        let request = CompletionRequest {
            tier: decision.tier,
            turns: vec![
                AgentTurn::Message(AgentMessage::text(MessageRole::System, SYNTHESISER_PROMPT)),
                AgentTurn::Message(build_user_message(summary_input, &attachments.parts)),
            ],
            tools: Vec::new(),
            options: Default::default(),
        };
        let purpose_str = purpose.as_str();
        let ctx = MessageCtx {
            run,
            subtask_id: None,
            role: "synthesiser",
            purpose: &purpose_str,
            decision: &decision,
            attachments_json: attachments.audit_json.clone(),
        };
        complete_stage(provider, &ctx, &request, remaining, tokens_used).await
    })
}

fn summary_input(prompt: &str, outcomes: &[SubtaskOutcome]) -> String {
    let mut input = format!("Pergunta do usuário: {prompt}\n\nResultados dos agentes:\n");
    for outcome in outcomes {
        let status = if outcome.succeeded { "Concluído:\n" } else { "Falhou: " };
        let line = format!(
            "- [{} #{}] {status}{}\n",
            outcome.agent_type.as_str(),
            outcome.subtask_id,
            outcome.text
        );
        input.push_str(&line);
    }
    input
}
