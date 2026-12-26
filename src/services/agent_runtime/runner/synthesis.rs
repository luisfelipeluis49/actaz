use super::*;

/// What the closing answer is written from: the results of the steps and the proposals they left for the user.
pub(super) struct Findings<'a> {
    pub(super) outcomes: &'a [SubtaskOutcome],
    pub(super) proposals: Vec<AgentProposal>,
}

impl<'a> Findings<'a> {
    /// Reads the proposals as they stand now: the user may have decided some while other steps still worked (#426).
    pub(super) async fn load(run: &AgentRun, outcomes: &'a [SubtaskOutcome]) -> laravel::Result<Self> {
        let proposals = AgentProposal::query()
            .filter(AgentProposal::firm_id.eq(run.firm_id) & AgentProposal::run_id.eq(run.id))
            .order_by(AgentProposal::id.asc())
            .get()
            .await?;
        Ok(Self { outcomes, proposals })
    }
}

const SYNTHESISER_PROMPT: &str = "Você é o sintetizador do Assistente jurídico do ActaZ. Consolide os resultados dos \
        subagentes em uma resposta clara em português do Brasil (pt-BR). \
        REGRAS OBRIGATÓRIAS:\n\
        1. Toda afirmação jurídica ou fática baseada em registros deve citar o identificador entre colchetes \
           exatamente como listado em \"Fontes disponíveis\" e retornado pelas ferramentas (ex.: [processo:12], \
           [prazo:34], [titulo:7], [vencimento:5], [compromisso:9], [tarefa:3], [audiencia:4], \
           [pericia:2], [publicacao:56], [financeiro:0], [documento:78], [contato:11]). Nunca troque o \
           prefixo nem invente identificadores ausentes.\n\
        2. Se fizer qualquer observação jurídica sem registro correspondente, marque explicitamente com [sem fonte vinculada].\n\
        3. Se algum subagente falhou, informe claramente o que está faltando na resposta.\n\
        4. Apenas leia e proponha; nunca execute ou simule protocolamentos, envios ou assinaturas.\n\
        5. As propostas da execução aparecem em cartões ao lado da resposta, e o usuário decide neles, até enquanto \
           você escreve. Use a situação listada em \"Propostas desta execução\": trate a aprovada como já registrada e \
           a recusada como não registrada. Da pendente, conte só o que foi preparado (\"Preparei a tarefa de ligar \
           para o cliente amanhã\") e não fale em decisão, aprovação ou cartão: quando a resposta for lida, ela pode \
           já estar decidida. Nunca peça confirmação no texto e nunca afirme que uma proposta pendente ou aprovada não \
           foi criada ou executada, mesmo que o resultado de um agente diga isso.\n\
        6. Escreva para o advogado, não para um programador: nunca mostre nomes internos de campos, situações ou \
           ferramentas, nem números de ID, e não use crases. Diga \"prazo interno\", \"prazo fatal\" e \"em \
           andamento\", e escreva as datas como 02/02/2027. A citação vem logo depois do nome do que ela comprova e \
           nunca no lugar dele: \"a réplica vence em 02/02/2027 [prazo:34]\", não \"o [prazo:34] vence\".";

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn run_synthesiser<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a AgentRun,
    prompt: &'a str,
    findings: &'a Findings<'a>,
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a RunRoutingContext,
    tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
    Box::pin(async move {
        let remaining = stage_remaining(budgets, tokens_used, deadline)?;
        let summary_input = summary_input(prompt, findings);
        let purpose = RoutingPurpose::Sintetizador;
        let has_attachments = !attachments.parts.is_empty();
        let decision = select_stage_decision(&purpose, routing, tokens_used, summary_input.len(), has_attachments)?;

        let system_prompt = synthesiser_system_prompt(run.workflow_key.as_deref());
        let request = CompletionRequest {
            tier: decision.tier,
            turns: vec![
                AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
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
        complete_stage(provider, &ctx, request, remaining, tokens_used).await
    })
}

fn synthesiser_system_prompt(workflow_key: Option<&str>) -> String {
    let Some(spec) = workflow_spec_from_opt(workflow_key) else {
        return SYNTHESISER_PROMPT.to_string();
    };
    format!(
        "{SYNTHESISER_PROMPT}\n\
         7. Fluxo jurídico versionado '{}' ({}): inicie a resposta com '{}' e preserve citações exatas como [clausula:ID], [lgpd:ID], [publicacao:ID], [processo:ID], [artigo:ID] e [autoridade:ID].",
        spec.label_pt, spec.prompt_version, spec.draft_disclaimer_pt,
    )
}

fn summary_input(prompt: &str, findings: &Findings) -> String {
    let outcomes = findings.outcomes;
    let mut input = format!("Pergunta do usuário: {prompt}\n\nResultados dos agentes:\n");
    for outcome in outcomes {
        let status = if outcome.succeeded { "Concluído:\n" } else { "Falhou: " };
        let line = format!("- Agente {}: {status}{}\n", outcome.agent_type.label_pt(), outcome.text);
        input.push_str(&line);
    }
    input.push_str(&proposal_lines(&findings.proposals));
    let refs = available_ref_list(outcomes);
    if !refs.is_empty() {
        input.push_str("\nFontes disponíveis: ");
        input.push_str(&refs.join(", "));
        input.push('\n');
    }
    input
}

/// One line per proposal, its state first; empty when the run proposed nothing.
fn proposal_lines(proposals: &[AgentProposal]) -> String {
    if proposals.is_empty() {
        return String::new();
    }
    let mut lines = String::from("\nPropostas desta execução:\n");
    for proposal in proposals {
        let state = match proposal.status.as_str() {
            PROPOSAL_STATUS_APPROVED => "aprovada pelo usuário e já registrada",
            PROPOSAL_STATUS_REJECTED => "recusada pelo usuário",
            _ => "pendente, à espera da decisão no cartão",
        };
        lines.push_str(&format!("- [{state}] \"{}\"\n", quotable(proposal_title(proposal))));
    }
    lines
}

/// The model learns that there is a proposal, and nothing of the words of a fault (#519).
fn proposal_title(proposal: &AgentProposal) -> &str {
    let title = proposal.title_encrypted.read("agent_proposals", proposal.id);
    title.ok().flatten().map_or("proposta sem título", String::as_str)
}

/// A title may repeat text from a document. On one line and without quotes of its own, it cannot pass for the state of
/// a proposal.
fn quotable(title: &str) -> String {
    title
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'")
}

fn available_ref_list(outcomes: &[SubtaskOutcome]) -> Vec<String> {
    let mut keys: Vec<String> = outcomes
        .iter()
        .flat_map(|o| o.citations.iter().map(|c| format!("[{}]", c.ref_key)))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}
