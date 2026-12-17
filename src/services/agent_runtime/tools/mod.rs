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

mod case_tools;
mod execute;
mod proposal_tool;
mod search;

use case_tools::*;
pub use execute::*;
use proposal_tool::*;
use search::*;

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
