//! Safe read-only MCP tool execution with live RBAC, unconditional sealed-case exclusion,
//! zero outbound LLM calls, and IDs-only audit logging (#397, ADR 0084).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::models::{FirmUser, User, record_activity};
use crate::services::agent_runtime::SubagentType;
use crate::services::agent_runtime::tools::{self, ToolContext, ToolExecutionOutput};
use crate::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
};
use crate::services::connectors::NoNetworkConnectorTransport;
use crate::services::public_api::AuthenticatedToken;

use super::catalog::{is_mcp_exposed, is_tool_permitted};

/// Provider sentinel passed into `ToolContext` during MCP calls so an MCP request can NEVER make
/// outbound LLM or embedding API calls.
struct DisabledMcpProvider;

impl LlmProvider for DisabledMcpProvider {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

pub enum ToolCallReply {
    Result { structured_content: Value, is_error: bool },
    ProtocolError { code: i64, message: &'static str },
}

/// Loads the token owner's live user row and active firm permissions.
pub async fn load_live_caller(auth: &AuthenticatedToken) -> laravel::Result<Option<(User, Vec<String>)>> {
    let Some(membership) = FirmUser::active_in_firm(auth.user_id, auth.firm_id).await? else {
        return Ok(None);
    };
    let Some(user) = User::find(auth.user_id).await? else {
        return Ok(None);
    };
    if user.deleted_at.is_some() {
        return Ok(None);
    }
    let permissions = membership.permission_keys().await?;
    Ok(Some((user, permissions)))
}

/// Executes one read-only tool over MCP, enforcing catalogue allowlist, live RBAC, `unsealed_only`,
/// and IDs-only `mcp.tool_called` auditing.
pub async fn execute_read_tool(
    auth: &AuthenticatedToken,
    user: &User,
    permissions: &[String],
    tool_name: &str,
    arguments: &Value,
) -> laravel::Result<ToolCallReply> {
    let Some(spec) = tools::find(tool_name) else {
        record_tool_audit(auth, "unknown", None, "not_found").await?;
        return Ok(ToolCallReply::ProtocolError {
            code: -32602,
            message: "Ferramenta desconhecida.",
        });
    };
    if !is_mcp_exposed(spec) {
        record_tool_audit(auth, spec.name, None, "denied").await?;
        return Ok(ToolCallReply::ProtocolError {
            code: -32602,
            message: "Ferramenta não disponível via MCP (somente leitura).",
        });
    }
    if !is_tool_permitted(spec, permissions) {
        record_tool_audit(auth, spec.name, None, "denied").await?;
        return Ok(ToolCallReply::ProtocolError {
            code: -32003,
            message: "Permissão insuficiente para executar esta ferramenta.",
        });
    }
    run_tool(auth, user, spec.name, arguments).await
}

async fn run_tool(
    auth: &AuthenticatedToken,
    user: &User,
    tool_name: &'static str,
    arguments: &Value,
) -> laravel::Result<ToolCallReply> {
    let provider = DisabledMcpProvider;
    let ctx = ToolContext {
        user,
        firm_id: auth.firm_id,
        run_id: 0,
        subtask_id: 0,
        agent_type: SubagentType::Processo,
        default_case_id: None,
        provider: &provider,
        embedding_model: "",
        connector_transport: Some(Arc::new(NoNetworkConnectorTransport)),
        unsealed_only: true,
    };
    let output = Box::pin(tools::call(&ctx, tool_name, arguments)).await?;
    let audit_outcome = normalize_outcome(output.outcome);
    let safe_case_id = safe_audited_case_id(arguments, &output);
    record_tool_audit(auth, tool_name, safe_case_id, audit_outcome).await?;
    Ok(ToolCallReply::Result {
        is_error: output.outcome != "ok",
        structured_content: output.result,
    })
}

fn normalize_outcome(outcome: &str) -> &'static str {
    match outcome {
        "ok" => "ok",
        "denied" => "denied",
        "not_found" => "not_found",
        _ => "error",
    }
}

/// Logs `legal_case_id` ONLY when the argument matched an open, non-sealed case in the caller's firm.
fn safe_audited_case_id(arguments: &Value, output: &ToolExecutionOutput) -> Option<i64> {
    let requested = arguments.get("legal_case_id").and_then(Value::as_i64)?;
    output.touched_case_ids.contains(&requested).then_some(requested)
}

async fn record_tool_audit(
    auth: &AuthenticatedToken,
    tool_name: &str,
    legal_case_id: Option<i64>,
    outcome: &'static str,
) -> laravel::Result<()> {
    let mut metadata = json!({
        "token_id": auth.token_id,
        "tool_name": tool_name,
        "outcome": outcome,
    });
    if let Some(case_id) = legal_case_id {
        metadata["legal_case_id"] = json!(case_id);
    }
    record_activity(
        Some(auth.firm_id),
        Some(auth.user_id),
        "mcp.tool_called",
        Some("personal_access_token"),
        Some(auth.token_id),
        metadata,
    )
    .await?;
    Ok(())
}
