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

use super::case_context::{CaseAccess, OpenCase, SEALED_PLACEHOLDER, can_view_cases, resolve_case};
use super::proposals::{
    CreateTaskProposalPayload, ImportExternalFileProposalPayload, ProposeMemoryProposalPayload,
    SaveVaultDraftProposalPayload, record_proposal,
};
use super::registry::SubagentType;

mod case_tools;
mod definitions;
mod execute;
mod proposal_tool;
mod search;

use case_tools::*;
use definitions::tool_definition;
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

impl ToolExecutionOutput {
    /// Output with no citations and no touched cases or sources.
    fn bare(outcome: &'static str, result: Value) -> Self {
        Self {
            outcome,
            result,
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        }
    }

    /// Successful output that touched exactly one case.
    fn for_case(result: Value, citations: Vec<ToolCitation>, case_id: i64) -> Self {
        Self {
            outcome: "ok",
            result,
            citations,
            touched_case_ids: vec![case_id],
            touched_sources: Vec::new(),
        }
    }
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
