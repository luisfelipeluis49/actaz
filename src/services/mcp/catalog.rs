//! Read-only tool catalogue adapter for ActaZ MCP (#397, ADR 0084).
//!
//! Sources tools directly from `agent_runtime::tools::catalog()`, filtered strictly to `ToolEffect::Read`
//! with a defensive exclusion list for privileged modules/names and live per-tool RBAC checks.

use serde_json::{Value, json};

use crate::services::agent_runtime::tools::{ToolEffect, ToolSpec, catalog};

/// Modules that MUST NEVER be exposed over MCP even if a future read tool is added to them.
/// External DMS connectors (`arquivos_externos`) are excluded so MCP never performs live outbound
/// Microsoft Graph calls, OAuth token writes, or exposes OneDrive/SharePoint folder names.
const FORBIDDEN_MODULES: &[&str] = &[
    "arquivos_externos",
    "credenciais",
    "certificados",
    "usuarios",
    "seguranca",
    "autenticacao",
    "tokens",
    "webhooks",
];

/// Tool name substrings that MUST NEVER be exposed over MCP.
const FORBIDDEN_NAME_TOKENS: &[&str] = &[
    "credential",
    "credencial",
    "certificate",
    "certificado",
    "password",
    "senha",
    "secret",
    "segredo",
    "token",
    "webhook",
    "2fa",
    "totp",
    "user",
    "usuario",
    "security",
    "seguranca",
    "signing",
    "assinatura",
    "pfx",
    "break_glass",
];

/// Whether `spec` is eligible for exposure over the read-only MCP server.
pub fn is_mcp_exposed(spec: &ToolSpec) -> bool {
    spec.effect == ToolEffect::Read && !is_forbidden(spec)
}

fn is_forbidden(spec: &ToolSpec) -> bool {
    let module = spec.module.to_ascii_lowercase();
    if FORBIDDEN_MODULES.iter().any(|m| *m == module) {
        return true;
    }
    let name = spec.name.to_ascii_lowercase();
    FORBIDDEN_NAME_TOKENS.iter().any(|token| name.contains(token))
}

/// Number of read-only tools currently exposed by the MCP catalogue.
pub fn read_tool_count() -> usize {
    catalog().filter(|spec| is_mcp_exposed(spec)).count()
}

/// Live RBAC check matching each tool handler's own policy gate (including `law.cases.view`
/// for case-scoped tools whose handlers resolve the case via `resolve_case`).
pub fn is_tool_permitted(spec: &ToolSpec, permissions: &[String]) -> bool {
    if !is_mcp_exposed(spec) {
        return false;
    }
    let has = |key: &str| permissions.iter().any(|p| p == key);
    match spec.name {
        "listar_clausulas_playbook" => has("modelos.usar") || has("modelos.gerir"),
        "resumo_horas" => has("timesheet.log") && has("law.cases.view"),
        "list_case_publications" => has("law.publications.view") && has("law.cases.view"),
        "list_case_documents" => has("law.vault.view") && has("law.cases.view"),
        "get_case_financial_summary" => has("finance.view") && has("law.cases.view"),
        _ => spec.permission.is_none_or(has),
    }
}

/// Formats all MCP-exposed tools that the token owner's live permissions allow.
pub fn list_tools_for(permissions: &[String]) -> Vec<Value> {
    catalog()
        .filter(|spec| is_tool_permitted(spec, permissions))
        .map(mcp_tool_descriptor)
        .collect()
}

fn mcp_tool_descriptor(spec: &ToolSpec) -> Value {
    json!({
        "name": spec.name,
        "title": spec.title,
        "description": spec.description,
        "inputSchema": (spec.input_schema)(),
        "annotations": {
            "readOnlyHint": true,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{is_forbidden, is_mcp_exposed, read_tool_count};
    use crate::services::agent_runtime::tools::{ToolEffect, catalog};

    #[test]
    fn exposes_only_read_tools_and_never_privileged_modules() {
        let exposed: Vec<_> = catalog().filter(|spec| is_mcp_exposed(spec)).collect();
        assert_eq!(exposed.len(), read_tool_count());
        assert_eq!(exposed.len(), 28, "expected 28 strictly local read tools");
        assert!(
            !exposed.iter().any(|spec| spec.name == "buscar_arquivos_externos"),
            "external connector tool must never be exposed over MCP"
        );

        for spec in &exposed {
            assert_eq!(spec.effect, ToolEffect::Read, "{} must be Read", spec.name);
            assert!(!is_forbidden(spec), "{} matched forbidden filter", spec.name);
            assert!(!spec.name.starts_with("propose_"), "{} is a proposal tool", spec.name);
        }

        let propose_count = catalog().filter(|s| s.effect == ToolEffect::Propose).count();
        assert!(propose_count > 0);
        for spec in catalog().filter(|s| s.effect == ToolEffect::Propose) {
            assert!(
                !is_mcp_exposed(spec),
                "Propose tool {} must never be exposed",
                spec.name
            );
        }
    }
}
