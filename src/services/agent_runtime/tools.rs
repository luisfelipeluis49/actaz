//! Read-only tools for specialized ERP subagents (#52, ADR 0048).
//!
//! All case-scoped tools resolve records through [`super::case_context::resolve_case`] and
//! enforce the requesting user's RBAC permissions. Every call is recorded in `agent_tool_calls`
//! (append-only) with encrypted result payloads.

use laravel::db;
use laravel::model::create;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::services::MicrosoftConnector;
use crate::models::agent_runtime::{
    PROPOSAL_KIND_CREATE_TASK, PROPOSAL_KIND_IMPORT_EXTERNAL_FILE, PROPOSAL_KIND_PROPOSE_MEMORY,
    PROPOSAL_KIND_SAVE_VAULT_DRAFT,
};
use crate::models::connector::{AUDIT_EVENT_AGENT_SEARCH, ConnectorAuditLog, ConnectorPolicy, PROVIDER_MICROSOFT_365};
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_PUBLICATION, SOURCE_VAULT_DOCUMENT};
use crate::models::{
    AgentRun, AgentToolCall, CaseExpense, CaseFeeAgreement, CaseFeeEvent, Deadline, DeadlinePolicy, FinancePolicy,
    Firm, Publication, PublicationPolicy, User, VaultDocument, VaultDocumentPolicy,
};
use crate::services::agents::{DEFAULT_EMBEDDING_DIMENSIONS, LlmProvider, ToolCall, ToolDefinition};
use crate::services::connectors::microsoft::MicrosoftGraphConnector;
use crate::services::connectors::{
    ConnectorError, ConnectorTransport, DocumentConnector, NoNetworkConnectorTransport, ReqwestConnectorTransport,
    effective_microsoft_enabled, oauth,
};
use crate::services::rag::{self, SearchFilters};
use crate::services::vault::DOCUMENT_KINDS;

use super::case_context::{CaseAccess, SEALED_PLACEHOLDER, can_view_cases, resolve_case};
use super::proposals::{
    CreateTaskProposalPayload, ImportExternalFileProposalPayload, ProposeMemoryProposalPayload,
    SaveVaultDraftProposalPayload, record_proposal,
};
use super::registry::SubagentType;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCitation {
    pub ref_key: String,
    pub kind: String,
    pub id: i64,
    pub label: String,
    pub href: String,
}

pub struct ToolExecutionOutput {
    pub outcome: &'static str,
    pub result: Value,
    pub citations: Vec<ToolCitation>,
    pub touched_case_ids: Vec<i64>,
    pub touched_sources: Vec<(String, i64, Option<i64>)>,
}

pub fn is_proposal_tool(name: &str) -> bool {
    matches!(
        name,
        "propose_case_task" | "propose_vault_draft" | "propose_firm_memory" | "propose_import_external_file"
    )
}

pub fn tool_definitions_for(agent_type: SubagentType) -> Vec<ToolDefinition> {
    agent_type
        .allowed_tools()
        .iter()
        .filter_map(|name| tool_definition(name))
        .collect()
}

pub fn read_only_tool_definitions_for(agent_type: SubagentType) -> Vec<ToolDefinition> {
    agent_type
        .allowed_tools()
        .iter()
        .filter(|name| !is_proposal_tool(name))
        .filter_map(|name| tool_definition(name))
        .collect()
}

fn tool_definition(name: &str) -> Option<ToolDefinition> {
    let case_id_schema = json!({
        "type": "object",
        "properties": {
            "legal_case_id": {
                "type": "integer",
                "description": "ID do processo no ERP"
            }
        },
        "required": ["legal_case_id"]
    });

    match name {
        "get_case_summary" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lê o resumo cadastral de um processo visível ao usuário.".to_string(),
            parameters: case_id_schema,
        }),
        "list_case_publications" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lista publicações/intimações recentes vinculadas ao processo.".to_string(),
            parameters: case_id_schema,
        }),
        "list_case_deadlines" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lista prazos processuais e materiais já calculados deterministicamente pelo sistema."
                .to_string(),
            parameters: case_id_schema,
        }),
        "get_case_financial_summary" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lê resumo financeiro do processo (acordos de honorários, eventos e despesas).".to_string(),
            parameters: case_id_schema,
        }),
        "list_case_documents" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lista apenas os metadados dos documentos do Cofre vinculados ao processo.".to_string(),
            parameters: case_id_schema,
        }),
        "documentos_exigidos" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Lista status e achados de validação dos documentos exigidos do processo (sem conteúdo de arquivos)."
                .to_string(),
            parameters: case_id_schema,
        }),
        "buscar_documentos" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Busca semântica em documentos do Cofre, processos, publicações e memória do escritório."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Consulta semântica" },
                    "legal_case_id": { "type": "integer", "description": "ID opcional do processo" },
                    "source_types": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["query"]
            }),
        }),
        "propose_case_task" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Propõe a criação de uma tarefa/lembrete vinculada a um processo (requer aprovação humana)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
                    "title": { "type": "string", "description": "Título da tarefa (até 255 caracteres)" },
                    "description": { "type": "string", "description": "Descrição opcional da tarefa" },
                    "priority": { "type": "string", "enum": ["low", "normal", "high"] },
                    "due_on": { "type": "string", "description": "Data prevista opcional (YYYY-MM-DD)" }
                },
                "required": ["legal_case_id", "title"]
            }),
        }),
        "propose_vault_draft" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Propõe salvar um rascunho de texto como documento no Cofre vinculado ao processo (requer aprovação humana)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
                    "title": { "type": "string", "description": "Título do documento (até 255 caracteres)" },
                    "kind": { "type": "string", "enum": ["contract", "petition", "power_of_attorney", "evidence", "receipt", "other"] },
                    "content": { "type": "string", "description": "Texto integral do rascunho" }
                },
                "required": ["legal_case_id", "title", "content"]
            }),
        }),
        "propose_firm_memory" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Propõe uma nova entrada na Memória do Escritório (requer aprovação humana)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Título da entrada (até 160 caracteres)" },
                    "content": { "type": "string", "description": "Conteúdo da entrada (até 4000 caracteres)" },
                    "scope": { "type": "string", "enum": ["firm", "personal"] },
                    "legal_case_id": { "type": "integer", "description": "ID opcional do processo relacionado" }
                },
                "required": ["title", "content"]
            }),
        }),
        "buscar_arquivos_externos" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Busca arquivos externos no Microsoft 365 (OneDrive/SharePoint) conectados pelo usuário, retornando apenas metadados."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Termo de busca pelo nome do arquivo" },
                    "drive_id": { "type": "string", "description": "ID opcional da biblioteca/drive" }
                },
                "required": ["query"]
            }),
        }),
        "propose_import_external_file" => Some(ToolDefinition {
            name: name.to_string(),
            description: "Propõe importar um arquivo externo do Microsoft 365 para o Cofre (requer aprovação humana)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "drive_id": { "type": "string", "description": "ID do drive/biblioteca de origem" },
                    "item_id": { "type": "string", "description": "ID do arquivo na origem" },
                    "title": { "type": "string", "description": "Título no Cofre (até 255 caracteres)" },
                    "kind": { "type": "string", "enum": ["contract", "petition", "power_of_attorney", "evidence", "receipt", "other"] },
                    "legal_case_id": { "type": "integer", "description": "ID opcional do processo no ERP" },
                    "contact_id": { "type": "integer", "description": "ID opcional do contato no ERP" }
                },
                "required": ["drive_id", "item_id", "title"]
            }),
        }),
        _ => None,
    }
}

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
fn execute_case_tool<'a>(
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

#[inline(never)]
async fn tool_list_case_publications(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<ToolExecutionOutput> {
    let publications = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(Some(case_id)))
        .order_by(Publication::availability_date.desc())
        .limit(20)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for pub_row in publications {
        if !PublicationPolicy::view(user, &pub_row).await {
            continue;
        }
        let ref_key = format!("publicacao:{}", pub_row.id);
        citations.push(ToolCitation {
            ref_key: ref_key.clone(),
            kind: "publicacao".to_string(),
            id: pub_row.id,
            label: format!("Publicação #{} ({})", pub_row.id, pub_row.tribunal),
            href: format!("/erp/juridico/publicacoes/{}", pub_row.id),
        });
        let excerpt: String = pub_row.raw_text.chars().take(400).collect();
        items.push(json!({
            "source_ref": ref_key,
            "id": pub_row.id,
            "tribunal": pub_row.tribunal,
            "communication_type": pub_row.communication_type,
            "document_type": pub_row.document_type,
            "availability_date": pub_row.availability_date.to_string(),
            "publication_date": pub_row.publication_date.map(|d| d.to_string()),
            "status": pub_row.status,
            "excerpt": excerpt,
        }));
    }
    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "legal_case_id": case_id,
            "publications": items,
        }),
        citations,
        touched_case_ids: vec![case_id],
        touched_sources: Vec::new(),
    })
}

#[inline(never)]
async fn tool_list_case_deadlines(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<ToolExecutionOutput> {
    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id))
        .order_by(Deadline::fatal_deadline.asc())
        .limit(30)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for d in deadlines {
        if !DeadlinePolicy::view(user, &d).await {
            continue;
        }
        let ref_key = format!("prazo:{}", d.id);
        citations.push(ToolCitation {
            ref_key: ref_key.clone(),
            kind: "prazo".to_string(),
            id: d.id,
            label: format!("Prazo #{}: {}", d.id, d.title),
            href: format!("/erp/juridico/prazos/{}", d.id),
        });
        let rule_version = d
            .calculation
            .as_ref()
            .and_then(|c| c.get("rule_version"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        items.push(json!({
            "source_ref": ref_key,
            "id": d.id,
            "title": d.title,
            "kind": d.kind,
            "availability_date": d.availability_date.map(|v| v.to_string()),
            "publication_date": d.publication_date.map(|v| v.to_string()),
            "soft_deadline": d.soft_deadline.to_string(),
            "fatal_deadline": d.fatal_deadline.to_string(),
            "workflow_status": d.workflow_status,
            "completed_at": d.completed_at.map(|v| v.to_string()),
            "cancelled_at": d.cancelled_at.map(|v| v.to_string()),
            "rule_version": rule_version,
        }));
    }
    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "legal_case_id": case_id,
            "deadlines": items,
        }),
        citations,
        touched_case_ids: vec![case_id],
        touched_sources: Vec::new(),
    })
}

#[inline(never)]
async fn tool_get_case_financial_summary(
    firm_id: i64,
    open_case: &super::case_context::OpenCase,
) -> laravel::Result<ToolExecutionOutput> {
    let agreements = CaseFeeAgreement::query()
        .filter(CaseFeeAgreement::firm_id.eq(firm_id) & CaseFeeAgreement::legal_case_id.eq(open_case.id))
        .order_by(CaseFeeAgreement::id.desc())
        .limit(10)
        .get()
        .await?;
    let events = CaseFeeEvent::query()
        .filter(CaseFeeEvent::firm_id.eq(firm_id) & CaseFeeEvent::legal_case_id.eq(open_case.id))
        .order_by(CaseFeeEvent::id.desc())
        .limit(20)
        .get()
        .await?;
    let expenses = CaseExpense::query()
        .filter(CaseExpense::firm_id.eq(firm_id) & CaseExpense::legal_case_id.eq(open_case.id))
        .order_by(CaseExpense::id.desc())
        .limit(20)
        .get()
        .await?;

    let ref_key = format!("financeiro:{}", open_case.id);
    let agreements_json: Vec<Value> = agreements
        .into_iter()
        .map(|a| {
            json!({
                "id": a.id,
                "fee_kind": a.fee_kind,
                "amount_cents": a.amount_cents,
                "success_bps": a.success_bps,
                "minimum_cents": a.minimum_cents,
                "effective_on": a.effective_on.to_string(),
            })
        })
        .collect();
    let events_json: Vec<Value> = events
        .into_iter()
        .map(|e| {
            json!({
                "id": e.id,
                "event_kind": e.event_kind,
                "amount_cents": e.amount_cents,
                "stage": e.stage,
                "recognition_on": e.recognition_on.to_string(),
            })
        })
        .collect();
    let expenses_json: Vec<Value> = expenses
        .into_iter()
        .map(|ex| {
            json!({
                "id": ex.id,
                "incurred_on": ex.incurred_on.to_string(),
                "amount_cents": ex.amount_cents,
                "reimbursable": ex.reimbursable,
                "status": ex.status,
            })
        })
        .collect();

    Ok(ToolExecutionOutput {
        outcome: "ok",
        citations: vec![ToolCitation {
            ref_key: ref_key.clone(),
            kind: "financeiro".to_string(),
            id: open_case.id,
            label: format!("Financeiro do processo #{}", open_case.id),
            href: format!("/erp/juridico/cases/{}", open_case.id),
        }],
        result: json!({
            "source_ref": ref_key,
            "legal_case_id": open_case.id,
            "currency": open_case.currency,
            "contracted_fee_cents": open_case.contracted_fee_cents,
            "cause_value_cents": open_case.cause_value_cents,
            "agreements": agreements_json,
            "fee_events": events_json,
            "expenses": expenses_json,
        }),
        touched_case_ids: vec![open_case.id],
        touched_sources: Vec::new(),
    })
}

#[inline(never)]
async fn tool_list_case_documents(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<ToolExecutionOutput> {
    let docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::legal_case_id.eq(Some(case_id))
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & VaultDocument::confidentiality_level.ne(crate::models::LEVEL_SIGILOSO),
        )
        .order_by(VaultDocument::id.desc())
        .limit(30)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for doc in docs {
        if doc.confidentiality_level == crate::models::LEVEL_SIGILOSO || !doc.is_visible_to(user).await? {
            continue;
        }
        let ref_key = format!("documento:{}", doc.id);
        let title = crate::services::vault::title(&doc).unwrap_or_else(|_| format!("Documento #{}", doc.id));
        citations.push(ToolCitation {
            ref_key: ref_key.clone(),
            kind: "documento".to_string(),
            id: doc.id,
            label: format!("Documento #{}: {title}", doc.id),
            href: "/erp/juridico/documentos".to_string(),
        });
        items.push(json!({
            "source_ref": ref_key,
            "id": doc.id,
            "title": title,
            "kind": doc.kind,
            "mime_type": doc.mime_type,
            "size_bytes": doc.size_bytes,
            "created_at": doc.created_at.to_string(),
        }));
    }
    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "legal_case_id": case_id,
            "documents": items,
        }),
        citations,
        touched_case_ids: vec![case_id],
        touched_sources: Vec::new(),
    })
}

#[inline(never)]
async fn tool_documentos_exigidos(firm_id: i64, case_id: i64) -> laravel::Result<ToolExecutionOutput> {
    let reqs = crate::models::DocumentRequirement::query()
        .filter(
            crate::models::DocumentRequirement::firm_id.eq(firm_id)
                & crate::models::DocumentRequirement::legal_case_id.eq(case_id),
        )
        .order_by(crate::models::DocumentRequirement::id.asc())
        .limit(50)
        .get()
        .await?;

    let mut items = Vec::with_capacity(reqs.len());
    for req in reqs {
        let latest = crate::models::DocumentValidationResult::query()
            .filter(
                crate::models::DocumentValidationResult::firm_id.eq(firm_id)
                    & crate::models::DocumentValidationResult::requirement_id.eq(req.id),
            )
            .order_by(crate::models::DocumentValidationResult::id.desc())
            .first()
            .await?;

        let finding = latest.map(|res| {
            let issues: Vec<String> = serde_json::from_str(res.issues_json_encrypted.as_str()).unwrap_or_default();
            json!({
                "outcome": res.outcome,
                "detected_kind": res.detected_kind,
                "kind_matches": res.kind_matches,
                "legibility": res.legibility,
                "within_max_age": res.within_max_age,
                "holder_name_matches": res.holder_name_matches,
                "completeness": res.completeness,
                "confidence": res.confidence,
                "issues": issues,
            })
        });

        items.push(json!({
            "id": req.id,
            "label": req.label_encrypted.as_str(),
            "expected_kind": req.expected_kind,
            "status": req.status,
            "manual_validation": req.manual_validation,
            "vault_document_id": req.vault_document_id,
            "latest_finding": finding,
        }));
    }

    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "legal_case_id": case_id,
            "requirements": items,
        }),
        citations: Vec::new(),
        touched_case_ids: vec![case_id],
        touched_sources: Vec::new(),
    })
}

fn denied_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "denied",
        result: json!({ "error": message }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

async fn execute_rag_search(
    user: &User,
    firm_id: i64,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    requested_case_id: Option<i64>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    let query = call
        .arguments
        .get("query")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if query.is_empty() {
        return Ok(ToolExecutionOutput {
            outcome: "error",
            result: json!({ "error": "Informe query para buscar documentos." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }

    let mut touched_case_ids = Vec::new();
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
                    citations: vec![ToolCitation {
                        ref_key: format!("processo:{id}"),
                        kind: "processo".to_string(),
                        id,
                        label: format!("{SEALED_PLACEHOLDER} (#{id})"),
                        href: format!("/erp/juridico/cases/{id}"),
                    }],
                    touched_case_ids: vec![id],
                    touched_sources: Vec::new(),
                });
            }
            CaseAccess::Open(open_case) => {
                touched_case_ids.push(open_case.id);
            }
        }
    }

    let source_types = call
        .arguments
        .get("source_types")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let hits = rag::search(
        user,
        firm_id,
        provider,
        embedding_model,
        DEFAULT_EMBEDDING_DIMENSIONS,
        query,
        SearchFilters {
            legal_case_id: requested_case_id,
            source_types,
            limit: rag::DEFAULT_SEARCH_LIMIT,
        },
    )
    .await?;

    let mut citations = Vec::with_capacity(hits.len());
    let mut items = Vec::with_capacity(hits.len());
    let mut touched_sources = Vec::with_capacity(hits.len());
    for hit in hits {
        if let Some(cid) = hit.legal_case_id {
            touched_case_ids.push(cid);
        } else if hit.source_type == SOURCE_LEGAL_CASE {
            touched_case_ids.push(hit.source_id);
        }
        touched_sources.push((hit.source_type.clone(), hit.source_id, hit.legal_case_id));
        let (kind, href) = match hit.source_type.as_str() {
            SOURCE_LEGAL_CASE => ("processo", format!("/erp/juridico/cases/{}", hit.source_id)),
            SOURCE_PUBLICATION => ("publicacao", format!("/erp/juridico/publicacoes/{}", hit.source_id)),
            SOURCE_VAULT_DOCUMENT => ("documento", "/erp/juridico/documentos".to_string()),
            SOURCE_FIRM_MEMORY => ("memoria", "/erp/juridico/memoria".to_string()),
            _ => continue,
        };
        let ref_key = format!("{kind}:{}", hit.source_id);
        citations.push(ToolCitation {
            ref_key: ref_key.clone(),
            kind: kind.to_string(),
            id: hit.source_id,
            label: hit.title.clone(),
            href,
        });
        items.push(json!({
            "source_ref": ref_key,
            "source_type": hit.source_type,
            "source_id": hit.source_id,
            "legal_case_id": hit.legal_case_id,
            "title": hit.title,
            "snippet": hit.snippet,
            "distance": hit.distance,
        }));
    }

    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({ "hits": items }),
        citations,
        touched_case_ids,
        touched_sources,
    })
}

async fn execute_proposal_tool(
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

fn str_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.arguments
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn proposal_error(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "error",
        result: json!({ "error": message }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

async fn execute_external_search(
    user: &User,
    firm_id: i64,
    connector_transport: Option<std::sync::Arc<dyn ConnectorTransport>>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    if !ConnectorPolicy::use_connectors(user, firm_id).await {
        return Ok(denied_output(
            "Permissão conectores.usar necessária para buscar arquivos externos.",
        ));
    }

    let config = laravel::config();
    let ms_config = config.section::<MicrosoftConnector>();
    let firm = Firm::find(firm_id).await?;
    if !effective_microsoft_enabled(ms_config, firm.as_ref()) {
        return Ok(ToolExecutionOutput {
            outcome: "not_configured",
            result: json!({
                "connected": false,
                "message": "Conector Microsoft 365 não configurado para este escritório.",
            }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }

    let query = call
        .arguments
        .get("query")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if query.is_empty() {
        return Ok(ToolExecutionOutput {
            outcome: "error",
            result: json!({ "error": "Informe o termo de busca." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }
    let drive_id = call
        .arguments
        .get("drive_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty());

    let transport: std::sync::Arc<dyn ConnectorTransport> = match connector_transport {
        Some(t) => t,
        None if config.app.env == laravel::config::app::Environment::Testing => {
            std::sync::Arc::new(NoNetworkConnectorTransport)
        }
        None => std::sync::Arc::new(ReqwestConnectorTransport),
    };

    let access_token = match oauth::get_valid_access_token(transport.as_ref(), ms_config, firm_id, user.id).await {
        Ok(token) => token,
        Err(ConnectorError::ReconnectRequired | ConnectorError::NotConfigured) => {
            return Ok(ToolExecutionOutput {
                outcome: "not_connected",
                result: json!({
                    "connected": false,
                    "message": "Microsoft 365 não conectado para este usuário.",
                }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
        Err(err) => {
            return Ok(ToolExecutionOutput {
                outcome: "error",
                result: json!({ "error": err.to_string() }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
    };

    let connector = MicrosoftGraphConnector::new(transport);
    let items = match connector.list_items(&access_token, drive_id, None, Some(query)).await {
        Ok(items) => items,
        Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
            return Ok(ToolExecutionOutput {
                outcome: "not_connected",
                result: json!({
                    "connected": false,
                    "message": "Microsoft 365 não conectado para este usuário.",
                }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
        Err(err) => {
            return Ok(ToolExecutionOutput {
                outcome: "error",
                result: json!({ "error": err.to_string() }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
    };

    let _ = ConnectorAuditLog::record(
        firm_id,
        user.id,
        PROVIDER_MICROSOFT_365,
        AUDIT_EVENT_AGENT_SEARCH,
        drive_id.map(str::to_string),
        None,
        None,
        None,
    )
    .await;

    let metadata: Vec<Value> = items
        .into_iter()
        .take(25)
        .map(|item| {
            json!({
                "opaque_ref": format!("{}:{}", item.drive_id, item.item_id),
                "name": item.name,
                "path": item.path,
                "modified_at": item.modified_at,
                "is_folder": item.is_folder,
                "size_bytes": item.size_bytes,
            })
        })
        .collect();

    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "connected": true,
            "items": metadata,
        }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    })
}
