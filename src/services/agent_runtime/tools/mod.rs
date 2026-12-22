//! Tools for the ERP agents (#52, ADR 0048), kept as one catalogue (#393).
//!
//! Each file covers one ERP module and declares its tools in `TOOLS`; [`catalog()`] lists them all. A tool reads data or
//! records a proposal, never more. Case-scoped tools resolve records through [`super::case_context::resolve_case`], and
//! every tool checks the requesting user's RBAC permissions. Every call of a run is recorded in `agent_tool_calls`
//! (append-only) with an encrypted result.

use laravel::db;
use laravel::model::create;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::{AgentRun, AgentToolCall, User};
use crate::services::agent_run_control;
use crate::services::agents::{LlmProvider, ToolCall, ToolDefinition};
use crate::services::connectors::ConnectorTransport;

use super::case_context::{CaseAccess, OpenCase, SEALED_PLACEHOLDER, can_view_cases, resolve_case};
use super::registry::SubagentType;

mod agenda;
mod args;
mod authority;
mod calculators;
mod cases;
mod court_events;
mod crm;
mod deadlines;
mod documents;
mod execute;
mod external_files;
mod finance;
mod funnel;
mod legislation;
mod lgpd;
mod memory;
mod obligations;
mod output;
mod propose;
mod publications;
mod spec;
mod stalled_cases;
mod templates;
mod timesheets;

use args::{
    bool_arg, check_period, choice_arg, date_arg, int_arg, limit_arg, period_arg, plain_arg, required_arg, str_arg,
    time_arg,
};
pub use execute::{execute_tool, execute_tool_with_mode, execute_tool_with_mode_and_connector};
pub use output::{ToolCitation, ToolExecutionOutput};
use output::{denied_output, error_output, not_found_output};
use propose::PROPOSALS_DISABLED;
pub use spec::{
    ToolContext, ToolEffect, ToolFuture, ToolResult, ToolSpec, ToolStop, call, catalog, find, list, tool_title,
};

pub fn tool_definitions_for(agent_type: SubagentType) -> Vec<ToolDefinition> {
    definitions(agent_type, |_| true)
}

pub fn read_only_tool_definitions_for(agent_type: SubagentType) -> Vec<ToolDefinition> {
    definitions(agent_type, |spec| spec.effect == ToolEffect::Read)
}

/// The agent's allowlist as the model receives it, in the allowlist's order.
fn definitions(agent_type: SubagentType, include: fn(&ToolSpec) -> bool) -> Vec<ToolDefinition> {
    agent_type
        .allowed_tools()
        .iter()
        .filter_map(|name| find(name))
        .filter(|spec| include(spec))
        .map(|spec| ToolDefinition {
            name: spec.name.to_string(),
            description: spec.description.to_string(),
            parameters: (spec.input_schema)(),
        })
        .collect()
}
