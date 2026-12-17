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
    let requested_case_id = call
        .arguments
        .get("legal_case_id")
        .and_then(|v| v.as_i64())
        .or(default_case_id);
    let argument_ids_json = match requested_case_id {
        Some(id) => json!({ "legal_case_id": id }).to_string(),
        None => json!({}).to_string(),
    };

    let output = if !agent_type.allowed_tools().contains(&call.name.as_str()) {
        ToolExecutionOutput {
            outcome: "denied",
            result: json!({ "error": "Ferramenta não permitida para este agente." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        }
    } else if is_proposal_tool(&call.name) && !allow_proposals {
        ToolExecutionOutput {
            outcome: "denied",
            result: json!({
                "error": "Ferramentas de proposta estão desabilitadas no modo de execução automática somente leitura."
            }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        }
    } else if call.name == "buscar_documentos" {
        Box::pin(execute_rag_search(
            user,
            firm_id,
            provider,
            embedding_model,
            requested_case_id,
            call,
        ))
        .await?
    } else if call.name == "buscar_arquivos_externos" {
        Box::pin(execute_external_search(user, firm_id, connector_transport, call)).await?
    } else if is_proposal_tool(&call.name) {
        Box::pin(execute_proposal_tool(
            user,
            firm_id,
            run_id,
            subtask_id,
            agent_type,
            requested_case_id,
            call,
        ))
        .await?
    } else if let Some(case_id) = requested_case_id {
        Box::pin(execute_case_tool(user, firm_id, &call.name, case_id)).await?
    } else {
        ToolExecutionOutput {
            outcome: "error",
            result: json!({ "error": "Informe legal_case_id para consultar o processo." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        }
    };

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

    let mut touched_cases = output.touched_case_ids.clone();
    touched_cases.sort_unstable();
    touched_cases.dedup();
    let tool_call_id = tool_call.id;
    for case_id in touched_cases {
        db::query!(
            "INSERT INTO agent_tool_call_cases (firm_id, tool_call_id, run_id, legal_case_id, created_at)
             VALUES ({firm_id}, {tool_call_id}, {run_id}, {case_id}, now())
             ON CONFLICT DO NOTHING"
        )
        .statement()
        .await?;
    }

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

    Ok(output)
}

#[inline(never)]
pub(super) fn execute_case_tool<'a>(
    user: &'a User,
    firm_id: i64,
    tool_name: &'a str,
    case_id: i64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<ToolExecutionOutput>> + Send + 'a>> {
    Box::pin(async move {
        match tool_name {
            "get_case_summary" => {
                if !can_view_cases(user, firm_id).await {
                    return Ok(denied_output(
                        "Permissão law.cases.view necessária para consultar processos.",
                    ));
                }
            }
            "list_case_publications" => {
                if !PublicationPolicy::view_any(user, firm_id).await {
                    return Ok(denied_output(
                        "Permissão law.publications.view necessária para consultar publicações.",
                    ));
                }
            }
            "list_case_deadlines" => {
                if !DeadlinePolicy::view_any(user, firm_id).await {
                    return Ok(denied_output(
                        "Permissão law.cases.view necessária para consultar prazos.",
                    ));
                }
            }
            "get_case_financial_summary" => {
                if !FinancePolicy::view(user, firm_id).await {
                    return Ok(denied_output(
                        "Permissão finance.view necessária para consultar dados financeiros.",
                    ));
                }
            }
            "list_case_documents" => {
                if !VaultDocumentPolicy::view(user, &firm_id).await {
                    return Ok(denied_output(
                        "Permissão law.vault.view necessária para listar documentos do Cofre.",
                    ));
                }
            }
            "documentos_exigidos" => {
                if !crate::models::DocumentRequirementPolicy::view_any(user, firm_id).await {
                    return Ok(denied_output(
                        "Permissão necessária para consultar documentos exigidos do processo.",
                    ));
                }
            }
            _ => {
                return Ok(ToolExecutionOutput {
                    outcome: "error",
                    result: json!({ "error": "Ferramenta desconhecida." }),
                    citations: Vec::new(),
                    touched_case_ids: Vec::new(),
                    touched_sources: Vec::new(),
                });
            }
        }

        match resolve_case(user, firm_id, case_id).await? {
            CaseAccess::NotFound => Ok(ToolExecutionOutput {
                outcome: "not_found",
                result: json!({ "error": "Processo não encontrado." }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            }),
            CaseAccess::Sealed { id } => Ok(ToolExecutionOutput {
                outcome: "sealed_placeholder",
                result: json!({
                    "legal_case_id": id,
                    "sealed": true,
                    "message": SEALED_PLACEHOLDER,
                }),
                citations: vec![ToolCitation {
                    ref_key: format!("processo:{id}"),
                    kind: "processo".to_string(),
                    id,
                    label: format!("{SEALED_PLACEHOLDER} (#{id})"),
                    href: format!("/erp/juridico/cases/{id}"),
                }],
                touched_case_ids: vec![id],
                touched_sources: Vec::new(),
            }),
            CaseAccess::Open(open_case) => match tool_name {
                "get_case_summary" => Ok(ToolExecutionOutput {
                    outcome: "ok",
                    citations: vec![ToolCitation {
                        ref_key: format!("processo:{}", open_case.id),
                        kind: "processo".to_string(),
                        id: open_case.id,
                        label: format!("Processo #{}: {}", open_case.id, open_case.title),
                        href: format!("/erp/juridico/cases/{}", open_case.id),
                    }],
                    result: json!({
                        "source_ref": format!("processo:{}", open_case.id),
                        "case": open_case,
                    }),
                    touched_case_ids: vec![open_case.id],
                    touched_sources: Vec::new(),
                }),
                "list_case_publications" => Box::pin(tool_list_case_publications(user, firm_id, open_case.id)).await,
                "list_case_deadlines" => Box::pin(tool_list_case_deadlines(user, firm_id, open_case.id)).await,
                "get_case_financial_summary" => Box::pin(tool_get_case_financial_summary(firm_id, &open_case)).await,
                "list_case_documents" => Box::pin(tool_list_case_documents(user, firm_id, open_case.id)).await,
                "documentos_exigidos" => Box::pin(tool_documentos_exigidos(firm_id, open_case.id)).await,
                _ => Ok(ToolExecutionOutput {
                    outcome: "error",
                    result: json!({ "error": "Ferramenta desconhecida." }),
                    citations: Vec::new(),
                    touched_case_ids: Vec::new(),
                    touched_sources: Vec::new(),
                }),
            },
        }
    })
}

pub(super) fn denied_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "denied",
        result: json!({ "error": message }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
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
    ToolExecutionOutput {
        outcome: "error",
        result: json!({ "error": message }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}
