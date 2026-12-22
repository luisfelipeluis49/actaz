//! Read-only Model Context Protocol (MCP) server exposing the assistant's `Read` tool catalogue (#397, ADR 0084).
//!
//! Off by default per firm (`firms.mcp_enabled = false`), authenticated by a `mcp:read` Personal Access Token,
//! dynamically scoped to the token owner's live RBAC permissions, and unconditionally excluding sealed cases
//! (Art. 189 CPC).

pub mod catalog;
pub mod execute;
pub mod origin;
pub mod protocol;

use laravel::db;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::models::{Firm, User, record_activity};
use crate::services::public_api::MCP_READ_SCOPE;

pub const PROTOCOL_2026_07_28: &str = "2026-07-28";
pub const PROTOCOL_2025_11_25: &str = "2025-11-25";
pub const PROTOCOL_2025_06_18: &str = "2025-06-18";
pub const DEFAULT_PROTOCOL_VERSION: &str = PROTOCOL_2026_07_28;
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 3] = [PROTOCOL_2026_07_28, PROTOCOL_2025_11_25, PROTOCOL_2025_06_18];

pub const MCP_ENDPOINT_PATH: &str = "/mcp";
pub const MCP_PROTOCOL_HEADER: &str = "mcp-protocol-version";

/// Toggles firm-level opt-in for the read-only MCP server. Enabling requires explicit LGPD acknowledgment.
pub async fn set_firm_mcp_enabled(
    firm_id: i64,
    actor_user_id: i64,
    enabled: bool,
    acknowledged: bool,
) -> laravel::Result<Firm> {
    if enabled && !acknowledged {
        let mut errors = InvalidInput::new();
        errors.add(
            "acknowledged".to_string(),
            "Confirme a ciência sobre o compartilhamento de dados com clientes de IA externos antes de ativar o servidor MCP."
                .to_string(),
        );
        return Err(errors.into());
    }

    let updated = persist_firm_mcp_enabled(firm_id, actor_user_id, enabled).await?;
    let action = if enabled { "mcp.enabled" } else { "mcp.disabled" };
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        action,
        Some("firm"),
        Some(firm_id),
        json!({ "enabled": enabled }),
    )
    .await?;
    Ok(updated)
}

async fn persist_firm_mcp_enabled(firm_id: i64, actor_user_id: i64, enabled: bool) -> laravel::Result<Firm> {
    let enabled_at = enabled.then(|| laravel::now().timestamp());
    let enabled_by = enabled.then_some(actor_user_id);
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .scalar::<i64>()
            .await?;
        tx.query(
            "UPDATE firms
             SET mcp_enabled = $1,
                 mcp_enabled_at = $2,
                 mcp_enabled_by = $3,
                 updated_at = NOW()
             WHERE id = $4
             RETURNING *",
        )
        .bind(enabled)
        .bind(enabled_at)
        .bind(enabled_by)
        .bind(firm_id)
        .select_one_as::<Firm>()
        .await?
        .ok_or_else(|| laravel::abort(404))
    })
    .await
}

/// Clears `firms.mcp_enabled_by` when the member who enabled MCP is removed from the firm (#105).
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE firms
         SET mcp_enabled_by = NULL, updated_at = NOW()
         WHERE id = {firm_id} AND mcp_enabled_by = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Builds the additive `mcp` Inertia prop for `GET /adm/api`.
pub async fn firm_mcp_prop(firm: &Firm, can_manage: bool) -> laravel::Result<Value> {
    let enabled_by_name = match firm.mcp_enabled_by {
        Some(user_id) => User::find(user_id).await?.map(|u| u.name),
        None => None,
    };
    Ok(json!({
        "enabled": firm.mcp_enabled,
        "enabled_at": firm.mcp_enabled_at.map(|ts| ts.as_second()),
        "enabled_by_name": enabled_by_name,
        "can_manage": can_manage,
        "endpoint_path": MCP_ENDPOINT_PATH,
        "scope_key": MCP_READ_SCOPE,
        "read_tool_count": catalog::read_tool_count(),
    }))
}
