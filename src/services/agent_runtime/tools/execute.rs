use super::*;

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool_with_mode_and_connector(
        user,
        firm_id,
        run_id,
        subtask_id,
        agent_type,
        default_case_id,
        provider,
        embedding_model,
        None,
        call,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_with_mode(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    call: &ToolCall,
    allow_proposals: bool,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool_with_mode_and_connector(
        user,
        firm_id,
        run_id,
        subtask_id,
        agent_type,
        default_case_id,
        provider,
        embedding_model,
        None,
        call,
        allow_proposals,
    )
    .await
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_with_mode_and_connector(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    connector_transport: Option<std::sync::Arc<dyn ConnectorTransport>>,
    call: &ToolCall,
    allow_proposals: bool,
) -> laravel::Result<ToolExecutionOutput> {
    let requested_case_id = requested_case_id(call, default_case_id);
    let argument_ids_json = argument_ids_json(requested_case_id);

    let output = match denied_by_policy(agent_type, call, allow_proposals) {
        Some(denied) => denied,
        None => {
            dispatch_allowed_tool(
                user,
                firm_id,
                run_id,
                subtask_id,
                agent_type,
                requested_case_id,
                provider,
                embedding_model,
                connector_transport,
                call,
            )
            .await?
        }
    };

    let tool_call_id = record_tool_call(firm_id, run_id, subtask_id, call, argument_ids_json, &output).await?;
    record_touched_cases(firm_id, tool_call_id, run_id, &output).await?;
    record_touched_sources(firm_id, tool_call_id, run_id, &output).await?;
    Ok(output)
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_allowed_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    requested_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    connector_transport: Option<std::sync::Arc<dyn ConnectorTransport>>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    match call.name.as_str() {
        "buscar_documentos" => {
            Box::pin(execute_rag_search(
                user,
                firm_id,
                provider,
                embedding_model,
                requested_case_id,
                call,
            ))
            .await
        }
        "buscar_arquivos_externos" => Box::pin(execute_external_search(user, firm_id, connector_transport, call)).await,
        "buscar_autoridade_juridica" => Box::pin(execute_authority_search(call)).await,
        "buscar_norma" => Box::pin(execute_norm_search(call)).await,
        "ler_artigo" => Box::pin(execute_read_article(call)).await,
        "listar_clausulas_playbook" => Box::pin(execute_list_playbook_clauses(user, firm_id, call)).await,
        "listar_solicitacoes_lgpd" => Box::pin(execute_list_lgpd_requests(user, firm_id, call)).await,
        name if is_proposal_tool(name) => {
            let proposal =
                execute_proposal_tool(user, firm_id, run_id, subtask_id, agent_type, requested_case_id, call);
            Box::pin(proposal).await
        }
        _ => Box::pin(execute_case_call(user, firm_id, call, requested_case_id)).await,
    }
}

fn requested_case_id(call: &ToolCall, default_case_id: Option<i64>) -> Option<i64> {
    call.arguments
        .get("legal_case_id")
        .and_then(|v| v.as_i64())
        .or(default_case_id)
}

fn argument_ids_json(requested_case_id: Option<i64>) -> String {
    match requested_case_id {
        Some(id) => json!({ "legal_case_id": id }).to_string(),
        None => json!({}).to_string(),
    }
}

async fn execute_case_call(
    user: &User,
    firm_id: i64,
    call: &ToolCall,
    requested_case_id: Option<i64>,
) -> laravel::Result<ToolExecutionOutput> {
    match requested_case_id {
        Some(case_id) => execute_case_tool(user, firm_id, &call.name, case_id).await,
        None => Ok(ToolExecutionOutput::bare(
            "error",
            json!({ "error": "Informe legal_case_id para consultar o processo." }),
        )),
    }
}

/// Returns a `denied` output when the agent may not call this tool in the current mode.
fn denied_by_policy(agent_type: SubagentType, call: &ToolCall, allow_proposals: bool) -> Option<ToolExecutionOutput> {
    if !agent_type.allowed_tools().contains(&call.name.as_str()) {
        return Some(denied_output("Ferramenta não permitida para este agente."));
    }
    if is_proposal_tool(&call.name) && !allow_proposals {
        return Some(denied_output(
            "Ferramentas de proposta estão desabilitadas no modo de execução automática somente leitura.",
        ));
    }
    None
}

async fn record_tool_call(
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    call: &ToolCall,
    argument_ids_json: String,
    output: &ToolExecutionOutput,
) -> laravel::Result<i64> {
    let mut cited_refs: Vec<String> = output.citations.iter().map(|c| c.ref_key.clone()).collect();
    cited_refs.sort();
    cited_refs.dedup();
    let cited_refs_json = serde_json::to_string(&cited_refs).unwrap_or_else(|_| "[]".to_string());

    let tool_call = create!(AgentToolCall {
        firm_id,
        run_id,
        subtask_id,
        tool_name: call.name.clone(),
        argument_ids_json,
        cited_refs_json: Some(cited_refs_json),
        outcome: output.outcome.to_string(),
        result_encrypted: Some(output.result.to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(tool_call.id)
}

async fn record_touched_cases(
    firm_id: i64,
    tool_call_id: i64,
    run_id: i64,
    output: &ToolExecutionOutput,
) -> laravel::Result<()> {
    let mut touched_cases = output.touched_case_ids.clone();
    touched_cases.sort_unstable();
    touched_cases.dedup();
    for case_id in touched_cases {
        db::query!(
            "INSERT INTO agent_tool_call_cases (firm_id, tool_call_id, run_id, legal_case_id, created_at)
             VALUES ({firm_id}, {tool_call_id}, {run_id}, {case_id}, now())
             ON CONFLICT DO NOTHING"
        )
        .statement()
        .await?;
    }
    Ok(())
}

async fn record_touched_sources(
    firm_id: i64,
    tool_call_id: i64,
    run_id: i64,
    output: &ToolExecutionOutput,
) -> laravel::Result<()> {
    let mut touched_sources = output.touched_sources.clone();
    touched_sources.sort();
    touched_sources.dedup();
    for (source_type, source_id, legal_case_id) in touched_sources {
        db::query!(
            "INSERT INTO agent_tool_call_sources (firm_id, tool_call_id, run_id, source_type, source_id, legal_case_id, created_at)
             VALUES ({firm_id}, {tool_call_id}, {run_id}, {source_type}, {source_id}, {legal_case_id}, now())
             ON CONFLICT DO NOTHING"
        )
        .statement()
        .await?;
    }
    Ok(())
}

#[inline(never)]
fn execute_case_tool<'a>(
    user: &'a User,
    firm_id: i64,
    tool_name: &'a str,
    case_id: i64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<ToolExecutionOutput>> + Send + 'a>> {
    Box::pin(async move {
        if let Some(denied) = case_tool_permission_denial(user, firm_id, tool_name).await {
            return Ok(denied);
        }
        match resolve_case(user, firm_id, case_id).await? {
            CaseAccess::NotFound => Ok(not_found_case_output()),
            CaseAccess::Sealed { id } => Ok(sealed_case_output(id)),
            CaseAccess::Open(open_case) => run_case_tool(user, firm_id, tool_name, &open_case).await,
        }
    })
}

/// Stops a tool call on a missing/hidden or sealed case; `None` means the case is open.
pub(super) async fn case_gate(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<Option<ToolExecutionOutput>> {
    Ok(match resolve_case(user, firm_id, case_id).await? {
        CaseAccess::NotFound => Some(not_found_case_output()),
        CaseAccess::Sealed { id } => Some(sealed_case_output(id)),
        CaseAccess::Open(_) => None,
    })
}

/// Checks the per-tool permission; `Some(output)` means the call must stop with that output.
async fn case_tool_permission_denial(user: &User, firm_id: i64, tool_name: &str) -> Option<ToolExecutionOutput> {
    let (allowed, message) = match tool_name {
        "get_case_summary" => (
            can_view_cases(user, firm_id).await,
            "Permissão law.cases.view necessária para consultar processos.",
        ),
        "list_case_publications" => (
            PublicationPolicy::view_any(user, firm_id).await,
            "Permissão law.publications.view necessária para consultar publicações.",
        ),
        "list_case_deadlines" => (
            DeadlinePolicy::view_any(user, firm_id).await,
            "Permissão law.cases.view necessária para consultar prazos.",
        ),
        "get_case_financial_summary" => (
            FinancePolicy::view(user, firm_id).await,
            "Permissão finance.view necessária para consultar dados financeiros.",
        ),
        "list_case_documents" => (
            VaultDocumentPolicy::view(user, &firm_id).await,
            "Permissão law.vault.view necessária para listar documentos do Cofre.",
        ),
        "documentos_exigidos" => (
            crate::models::DocumentRequirementPolicy::view_any(user, firm_id).await,
            "Permissão necessária para consultar documentos exigidos do processo.",
        ),
        _ => return Some(unknown_tool_output()),
    };
    (!allowed).then(|| denied_output(message))
}

fn unknown_tool_output() -> ToolExecutionOutput {
    ToolExecutionOutput::bare("error", json!({ "error": "Ferramenta desconhecida." }))
}

fn not_found_case_output() -> ToolExecutionOutput {
    ToolExecutionOutput::bare("not_found", json!({ "error": "Processo não encontrado." }))
}

fn sealed_case_output(id: i64) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "sealed_placeholder",
        result: json!({
            "legal_case_id": id,
            "sealed": true,
            "message": SEALED_PLACEHOLDER,
        }),
        citations: vec![ToolCitation::internal(
            format!("processo:{id}"),
            "processo",
            id,
            format!("{SEALED_PLACEHOLDER} (#{id})"),
            format!("/erp/juridico/cases/{id}"),
        )],
        touched_case_ids: vec![id],
        touched_sources: Vec::new(),
    }
}

async fn run_case_tool(
    user: &User,
    firm_id: i64,
    tool_name: &str,
    open_case: &OpenCase,
) -> laravel::Result<ToolExecutionOutput> {
    match tool_name {
        "get_case_summary" => Ok(case_summary_output(open_case)),
        "list_case_publications" => Box::pin(tool_list_case_publications(user, firm_id, open_case.id)).await,
        "list_case_deadlines" => Box::pin(tool_list_case_deadlines(user, firm_id, open_case.id)).await,
        "get_case_financial_summary" => Box::pin(tool_get_case_financial_summary(firm_id, open_case)).await,
        "list_case_documents" => Box::pin(tool_list_case_documents(user, firm_id, open_case.id)).await,
        "documentos_exigidos" => Box::pin(tool_documentos_exigidos(firm_id, open_case.id)).await,
        _ => Ok(unknown_tool_output()),
    }
}

fn case_summary_output(open_case: &OpenCase) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "ok",
        citations: vec![ToolCitation::internal(
            format!("processo:{}", open_case.id),
            "processo",
            open_case.id,
            format!("Processo #{}: {}", open_case.id, open_case.title),
            format!("/erp/juridico/cases/{}", open_case.id),
        )],
        result: json!({
            "source_ref": format!("processo:{}", open_case.id),
            "case": open_case,
        }),
        touched_case_ids: vec![open_case.id],
        touched_sources: Vec::new(),
    }
}

pub(super) fn denied_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("denied", json!({ "error": message }))
}

pub(super) fn str_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.arguments
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(super) fn proposal_error(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("error", json!({ "error": message }))
}
