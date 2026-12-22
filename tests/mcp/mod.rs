mod hardening;
mod protocol;
mod sealed_coverage;
mod security;
mod tools;

use app::models::{Firm, User};
use app::services::mcp;
use app::services::public_api::{self, MCP_READ_SCOPE};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

pub async fn enable_mcp(firm_id: i64, admin_id: i64) -> laravel::Result<Firm> {
    mcp::set_firm_mcp_enabled(firm_id, admin_id, true, true).await
}

pub async fn issue_mcp_bearer(firm_id: i64, user: &User) -> laravel::Result<(i64, String)> {
    let issued = public_api::create_token(firm_id, user.id, "MCP Client", &[MCP_READ_SCOPE.to_string()], None).await?;
    Ok((issued.token.id, format!("Bearer {}", issued.plaintext)))
}

pub async fn mcp_rpc(app: &Application, bearer: &str, payload: Value) -> TestResponse {
    app.post("/mcp").header("Authorization", bearer).json(payload).await
}

pub async fn mcp_tool_call(app: &Application, bearer: &str, name: &str, arguments: Value) -> TestResponse {
    mcp_rpc(
        app,
        bearer,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
    .await
}
