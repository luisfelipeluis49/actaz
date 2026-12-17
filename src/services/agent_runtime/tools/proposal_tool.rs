use super::*;

pub(super) async fn execute_proposal_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    requested_case_id: Option<i64>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    let Some(run) = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::id.eq(run_id))
        .first()
        .await?
    else {
        return Ok(ToolExecutionOutput {
            outcome: "not_found",
            result: json!({ "error": "Execução não encontrada." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    };

    if run.plan_auto_approved {
        return Ok(ToolExecutionOutput {
            outcome: "denied",
            result: json!({
                "error": "Ferramentas de proposta estão desabilitadas no modo de execução automática somente leitura."
            }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }

    if let Some(case_id) = requested_case_id {
        match resolve_case(user, firm_id, case_id).await? {
            CaseAccess::NotFound => {
                return Ok(ToolExecutionOutput {
                    outcome: "not_found",
                    result: json!({ "error": "Processo não encontrado." }),
                    citations: Vec::new(),
                    touched_case_ids: Vec::new(),
                    touched_sources: Vec::new(),
                });
            }
            CaseAccess::Sealed { id } => {
                return Ok(ToolExecutionOutput {
                    outcome: "sealed_placeholder",
                    result: json!({
                        "legal_case_id": id,
                        "sealed": true,
                        "message": SEALED_PLACEHOLDER,
                    }),
                    citations: Vec::new(),
                    touched_case_ids: vec![id],
                    touched_sources: Vec::new(),
                });
            }
            CaseAccess::Open(_) => {}
        }
    }

    match call.name.as_str() {
        "propose_case_task" => {
            let Some(case_id) = requested_case_id else {
                return Ok(proposal_error("Informe legal_case_id para propor uma tarefa."));
            };
            let title = str_arg(call, "title").unwrap_or_default();
            if title.is_empty() || title.len() > 255 {
                return Ok(proposal_error("Informe um título válido (até 255 caracteres)."));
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
            let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            let proposal = record_proposal(
                firm_id,
                run.session_id,
                run_id,
                subtask_id,
                Some(case_id),
                agent_type.as_str(),
                PROPOSAL_KIND_CREATE_TASK,
                &format!("Criar tarefa: {title}"),
                &payload_json,
            )
            .await?;

            Ok(ToolExecutionOutput {
                outcome: "ok",
                result: json!({
                    "proposal_id": proposal.id,
                    "status": "pending_approval",
                    "kind": PROPOSAL_KIND_CREATE_TASK,
                    "legal_case_id": case_id,
                    "title": title,
                }),
                citations: Vec::new(),
                touched_case_ids: vec![case_id],
                touched_sources: Vec::new(),
            })
        }
        "propose_vault_draft" => {
            let Some(case_id) = requested_case_id else {
                return Ok(proposal_error(
                    "Informe legal_case_id para propor um rascunho no Cofre.",
                ));
            };
            let title = str_arg(call, "title").unwrap_or_default();
            let content = str_arg(call, "content").unwrap_or_default();
            if title.is_empty() || title.len() > 255 || content.is_empty() {
                return Ok(proposal_error(
                    "Informe título (até 255 caracteres) e conteúdo do rascunho.",
                ));
            }
            let kind = str_arg(call, "kind")
                .filter(|k| DOCUMENT_KINDS.contains(&k.as_str()))
                .unwrap_or_else(|| "other".to_string());
            let payload = SaveVaultDraftProposalPayload {
                legal_case_id: case_id,
                title: title.clone(),
                kind,
                content,
            };
            let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            let proposal = record_proposal(
                firm_id,
                run.session_id,
                run_id,
                subtask_id,
                Some(case_id),
                agent_type.as_str(),
                PROPOSAL_KIND_SAVE_VAULT_DRAFT,
                &format!("Salvar rascunho no Cofre: {title}"),
                &payload_json,
            )
            .await?;

            Ok(ToolExecutionOutput {
                outcome: "ok",
                result: json!({
                    "proposal_id": proposal.id,
                    "status": "pending_approval",
                    "kind": PROPOSAL_KIND_SAVE_VAULT_DRAFT,
                    "legal_case_id": case_id,
                    "title": title,
                }),
                citations: Vec::new(),
                touched_case_ids: vec![case_id],
                touched_sources: Vec::new(),
            })
        }
        "propose_firm_memory" => {
            let title = str_arg(call, "title").unwrap_or_default();
            let content = str_arg(call, "content").unwrap_or_default();
            if title.is_empty() || title.len() > 160 || content.is_empty() || content.len() > 4000 {
                return Ok(proposal_error(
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
                legal_case_id: requested_case_id,
            };
            let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            let proposal = record_proposal(
                firm_id,
                run.session_id,
                run_id,
                subtask_id,
                requested_case_id,
                agent_type.as_str(),
                PROPOSAL_KIND_PROPOSE_MEMORY,
                &format!("Adicionar à memória do escritório: {title}"),
                &payload_json,
            )
            .await?;

            Ok(ToolExecutionOutput {
                outcome: "ok",
                result: json!({
                    "proposal_id": proposal.id,
                    "status": "pending_approval",
                    "kind": PROPOSAL_KIND_PROPOSE_MEMORY,
                    "title": title,
                }),
                citations: Vec::new(),
                touched_case_ids: requested_case_id.into_iter().collect(),
                touched_sources: Vec::new(),
            })
        }
        "propose_import_external_file" => {
            let Some(drive_id) = str_arg(call, "drive_id") else {
                return Ok(proposal_error("Informe drive_id do arquivo externo."));
            };
            let Some(item_id) = str_arg(call, "item_id") else {
                return Ok(proposal_error("Informe item_id do arquivo externo."));
            };
            let title = str_arg(call, "title").unwrap_or_default();
            if title.is_empty() || title.len() > 255 {
                return Ok(proposal_error("Informe um título válido (até 255 caracteres)."));
            }
            let kind = str_arg(call, "kind")
                .filter(|k| DOCUMENT_KINDS.contains(&k.as_str()))
                .unwrap_or_else(|| "other".to_string());
            let contact_id = call.arguments.get("contact_id").and_then(|v| v.as_i64());
            let payload = ImportExternalFileProposalPayload {
                drive_id,
                item_id,
                title: title.clone(),
                kind,
                legal_case_id: requested_case_id,
                contact_id,
            };
            let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            let proposal = record_proposal(
                firm_id,
                run.session_id,
                run_id,
                subtask_id,
                requested_case_id,
                agent_type.as_str(),
                PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
                &format!("Importar arquivo externo: {title}"),
                &payload_json,
            )
            .await?;

            Ok(ToolExecutionOutput {
                outcome: "ok",
                result: json!({
                    "proposal_id": proposal.id,
                    "status": "pending_approval",
                    "kind": PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
                    "title": title,
                }),
                citations: Vec::new(),
                touched_case_ids: requested_case_id.into_iter().collect(),
                touched_sources: Vec::new(),
            })
        }
        _ => Ok(proposal_error("Ferramenta de proposta desconhecida.")),
    }
}
