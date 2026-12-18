use super::*;

/// Where a proposal is recorded: the run, subtask and agent that produced it.
struct ProposalOrigin {
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
}

/// A validated proposal tool call, ready to be recorded.
struct PreparedProposal {
    case_id: Option<i64>,
    kind: &'static str,
    summary: String,
    payload_json: String,
    title: String,
    /// Include `legal_case_id` in the tool result (case-scoped proposals only).
    echo_case_id: bool,
}

pub(super) async fn execute_proposal_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    requested_case_id: Option<i64>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    let run = match gate_proposal(user, firm_id, run_id, requested_case_id).await? {
        Ok(run) => run,
        Err(stop) => return Ok(stop),
    };
    let prepared = match prepare_proposal(call, requested_case_id) {
        Ok(prepared) => prepared,
        Err(rejection) => return Ok(rejection),
    };
    let origin = ProposalOrigin {
        firm_id,
        session_id: run.session_id,
        run_id,
        subtask_id,
        agent_type,
    };
    record_prepared(&origin, prepared).await
}

/// The run, unless proposals are not allowed for it or for the requested case (then the tool output to return).
async fn gate_proposal(
    user: &User,
    firm_id: i64,
    run_id: i64,
    requested_case_id: Option<i64>,
) -> laravel::Result<Result<AgentRun, ToolExecutionOutput>> {
    let Some(run) = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::id.eq(run_id))
        .first()
        .await?
    else {
        return Ok(Err(ToolExecutionOutput::bare(
            "not_found",
            json!({ "error": "Execução não encontrada." }),
        )));
    };
    if run.plan_auto_approved {
        return Ok(Err(denied_output(
            "Ferramentas de proposta estão desabilitadas no modo de execução automática somente leitura.",
        )));
    }
    if let Some(case_id) = requested_case_id
        && let Some(stop) = case_gate(user, firm_id, case_id).await?
    {
        // Proposals never cite a sealed case, even by placeholder.
        return Ok(Err(ToolExecutionOutput {
            citations: Vec::new(),
            ..stop
        }));
    }
    Ok(Ok(run))
}

#[allow(clippy::result_large_err)]
fn prepare_proposal(call: &ToolCall, case_id: Option<i64>) -> Result<PreparedProposal, ToolExecutionOutput> {
    match call.name.as_str() {
        "propose_case_task" => prepare_case_task(call, case_id),
        "propose_vault_draft" => prepare_vault_draft(call, case_id),
        "propose_firm_memory" => prepare_firm_memory(call, case_id),
        "propose_import_external_file" => prepare_import_external_file(call, case_id),
        _ => Err(proposal_error("Ferramenta de proposta desconhecida.")),
    }
}

fn payload_to_json<T: Serialize>(payload: &T) -> String {
    serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string())
}

fn document_kind_arg(call: &ToolCall) -> String {
    str_arg(call, "kind")
        .filter(|k| DOCUMENT_KINDS.contains(&k.as_str()))
        .unwrap_or_else(|| "other".to_string())
}

#[allow(clippy::result_large_err)]
fn prepare_case_task(call: &ToolCall, case_id: Option<i64>) -> Result<PreparedProposal, ToolExecutionOutput> {
    let Some(case_id) = case_id else {
        return Err(proposal_error("Informe legal_case_id para propor uma tarefa."));
    };
    let title = str_arg(call, "title").unwrap_or_default();
    if title.is_empty() || title.len() > 255 {
        return Err(proposal_error("Informe um título válido (até 255 caracteres)."));
    }
    let priority = match str_arg(call, "priority").as_deref() {
        Some("low") => "low".to_string(),
        Some("high") => "high".to_string(),
        _ => "normal".to_string(),
    };
    let payload = CreateTaskProposalPayload {
        legal_case_id: case_id,
        title: title.clone(),
        description: str_arg(call, "description"),
        priority,
        due_on: str_arg(call, "due_on"),
    };
    Ok(PreparedProposal {
        case_id: Some(case_id),
        kind: PROPOSAL_KIND_CREATE_TASK,
        summary: format!("Criar tarefa: {title}"),
        payload_json: payload_to_json(&payload),
        title,
        echo_case_id: true,
    })
}

#[allow(clippy::result_large_err)]
fn prepare_vault_draft(call: &ToolCall, case_id: Option<i64>) -> Result<PreparedProposal, ToolExecutionOutput> {
    let Some(case_id) = case_id else {
        return Err(proposal_error(
            "Informe legal_case_id para propor um rascunho no Cofre.",
        ));
    };
    let title = str_arg(call, "title").unwrap_or_default();
    let content = str_arg(call, "content").unwrap_or_default();
    if title.is_empty() || title.len() > 255 || content.is_empty() {
        return Err(proposal_error(
            "Informe título (até 255 caracteres) e conteúdo do rascunho.",
        ));
    }
    let payload = SaveVaultDraftProposalPayload {
        legal_case_id: case_id,
        title: title.clone(),
        kind: document_kind_arg(call),
        content,
    };
    Ok(PreparedProposal {
        case_id: Some(case_id),
        kind: PROPOSAL_KIND_SAVE_VAULT_DRAFT,
        summary: format!("Salvar rascunho no Cofre: {title}"),
        payload_json: payload_to_json(&payload),
        title,
        echo_case_id: true,
    })
}

#[allow(clippy::result_large_err)]
fn prepare_firm_memory(call: &ToolCall, case_id: Option<i64>) -> Result<PreparedProposal, ToolExecutionOutput> {
    let title = str_arg(call, "title").unwrap_or_default();
    let content = str_arg(call, "content").unwrap_or_default();
    if title.is_empty() || title.len() > 160 || content.is_empty() || content.len() > 4000 {
        return Err(proposal_error(
            "Informe título (até 160 caracteres) e conteúdo (até 4000 caracteres).",
        ));
    }
    let scope = match str_arg(call, "scope").as_deref() {
        Some(SCOPE_PERSONAL) => SCOPE_PERSONAL.to_string(),
        _ => SCOPE_FIRM.to_string(),
    };
    let payload = ProposeMemoryProposalPayload {
        title: title.clone(),
        content,
        scope,
        legal_case_id: case_id,
    };
    Ok(PreparedProposal {
        case_id,
        kind: PROPOSAL_KIND_PROPOSE_MEMORY,
        summary: format!("Adicionar à memória do escritório: {title}"),
        payload_json: payload_to_json(&payload),
        title,
        echo_case_id: false,
    })
}

#[allow(clippy::result_large_err)]
fn prepare_import_external_file(
    call: &ToolCall,
    case_id: Option<i64>,
) -> Result<PreparedProposal, ToolExecutionOutput> {
    let Some(drive_id) = str_arg(call, "drive_id") else {
        return Err(proposal_error("Informe drive_id do arquivo externo."));
    };
    let Some(item_id) = str_arg(call, "item_id") else {
        return Err(proposal_error("Informe item_id do arquivo externo."));
    };
    let title = str_arg(call, "title").unwrap_or_default();
    if title.is_empty() || title.len() > 255 {
        return Err(proposal_error("Informe um título válido (até 255 caracteres)."));
    }
    let payload = ImportExternalFileProposalPayload {
        drive_id,
        item_id,
        title: title.clone(),
        kind: document_kind_arg(call),
        legal_case_id: case_id,
        contact_id: call.arguments.get("contact_id").and_then(|v| v.as_i64()),
    };
    Ok(PreparedProposal {
        case_id,
        kind: PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
        summary: format!("Importar arquivo externo: {title}"),
        payload_json: payload_to_json(&payload),
        title,
        echo_case_id: false,
    })
}

async fn record_prepared(origin: &ProposalOrigin, prepared: PreparedProposal) -> laravel::Result<ToolExecutionOutput> {
    let proposal = record_proposal(
        origin.firm_id,
        origin.session_id,
        origin.run_id,
        origin.subtask_id,
        prepared.case_id,
        origin.agent_type.as_str(),
        prepared.kind,
        &prepared.summary,
        &prepared.payload_json,
    )
    .await?;

    let mut result = json!({
        "proposal_id": proposal.id,
        "status": "pending_approval",
        "kind": prepared.kind,
        "title": prepared.title,
    });
    if prepared.echo_case_id {
        result["legal_case_id"] = json!(prepared.case_id);
    }
    Ok(ToolExecutionOutput {
        outcome: "ok",
        result,
        citations: Vec::new(),
        touched_case_ids: prepared.case_id.into_iter().collect(),
        touched_sources: Vec::new(),
    })
}
