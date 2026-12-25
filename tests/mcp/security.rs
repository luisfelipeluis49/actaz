use app::models::{Firm, FirmUser, Profile, User};
use app::services::agent_runtime::tools::{ToolEffect, catalog};
use app::services::mcp::catalog::is_mcp_exposed;
use app::services::public_api::{self, MCP_READ_SCOPE, PublicApiRateLimitOverride};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_profile, seeded_user};

use super::{enable_mcp, issue_mcp_bearer, mcp_rpc, mcp_tool_call};

#[laravel::test]
async fn mcp_enforces_token_auth_scope_isolation_and_firm_switch(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    app.post("/mcp").json(ping.clone()).await.assert_unauthorized();
    mcp_rpc(&app, "Bearer actaz_pat_invalid_secret", ping.clone())
        .await
        .assert_unauthorized();

    let (token_id, mcp_bearer) = issue_mcp_bearer(firm.id, &admin).await?;
    // Off by default -> 403 even with valid mcp:read PAT.
    mcp_rpc(&app, &mcp_bearer, ping.clone()).await.assert_forbidden();
    // mcp:read must NOT substitute for /api/v1/* scopes.
    app.get("/api/v1/cases")
        .header("Authorization", &mcp_bearer)
        .await
        .assert_forbidden();

    enable_mcp(firm.id, admin.id).await?;
    mcp_rpc(&app, &mcp_bearer, ping.clone()).await.assert_ok();

    // Non-mcp:read token must receive 403 on /mcp.
    let cases_only = public_api::create_token(firm.id, admin.id, "API", &["cases:read".to_string()], None).await?;
    mcp_rpc(&app, &format!("Bearer {}", cases_only.plaintext), ping.clone())
        .await
        .assert_forbidden();

    // Revoked token -> 401.
    public_api::revoke_token(firm.id, admin.id, token_id).await?;
    mcp_rpc(&app, &mcp_bearer, ping.clone()).await.assert_unauthorized();

    // Expired token -> 401.
    let exp = public_api::create_token(firm.id, admin.id, "Exp", &[MCP_READ_SCOPE.to_string()], Some(1)).await?;
    app.travel(2.days());
    mcp_rpc(&app, &format!("Bearer {}", exp.plaintext), ping)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn mcp_enforces_rate_limits_with_retry_after_and_no_store(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let rate_override = PublicApiRateLimitOverride::default();
    rate_override.set(1, 2);
    app.swap(rate_override);

    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    mcp_rpc(&app, &bearer, ping.clone()).await.assert_ok();
    let throttled = mcp_rpc(&app, &bearer, ping).await;
    throttled.assert_status(429);
    assert!(throttled.header("retry-after").is_some());
    assert_eq!(throttled.header("cache-control"), Some("private, no-store"));
    assert!(throttled.header("mcp-protocol-version").is_some());
    Ok(())
}

#[laravel::test]
async fn mcp_rejects_propose_tools_and_enforces_live_rbac(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;

    let crm_only = member_with_permissions(&firm, &["crm.contacts.view"]).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &crm_only).await?;

    let listed = mcp_rpc(
        &app,
        &bearer,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await;
    listed.assert_ok();
    assert_crm_only_tool_list(&listed.json());

    let propose = mcp_tool_call(&app, &bearer, "propose_case_task", json!({ "title": "Tarefa" })).await;
    propose.assert_ok();
    assert_eq!(propose.json()["error"]["code"], -32602);

    let forbidden_tool = mcp_tool_call(&app, &bearer, "get_case_summary", json!({ "legal_case_id": 1 })).await;
    forbidden_tool.assert_ok();
    assert_eq!(forbidden_tool.json()["error"]["code"], -32003);

    let empty = Profile::factory().create().await?;
    db::query!("UPDATE firm_user SET profile_id = {empty.id} WHERE firm_id = {firm.id} AND user_id = {crm_only.id}")
        .update()
        .await?;
    mcp_rpc(
        &app,
        &bearer,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await
    .assert_forbidden();
    Ok(())
}

fn assert_crm_only_tool_list(body: &serde_json::Value) {
    let names: Vec<String> = body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"buscar_contatos".to_string()));
    assert!(!names.contains(&"get_case_summary".to_string()));
    assert!(!names.contains(&"propose_case_task".to_string()));
}

#[laravel::test]
async fn member_removal_clears_mcp_enabled_by_and_revokes_mcp_token(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin_profile = seeded_profile("Administrator").await?;
    let second_admin = User::factory().create().await?;
    let membership = create!(FirmUser {
        firm_id: firm.id,
        user_id: second_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    enable_mcp(firm.id, second_admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &second_admin).await?;
    app::services::member_removal::remove(membership.user_id, &membership, &Default::default()).await?;

    let refreshed = Firm::find_or_fail(firm.id).await?;
    assert_eq!(refreshed.mcp_enabled_by, None);
    mcp_rpc(&app, &bearer, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();
    Ok(())
}

#[test]
fn mcp_catalog_never_exposes_propose_or_privileged_security_tools() {
    let forbidden = [
        "credential",
        "credencial",
        "certificate",
        "certificado",
        "password",
        "senha",
        "secret",
        "token",
        "webhook",
        "2fa",
        "user",
        "usuario",
        "security",
        "seguranca",
        "pfx",
        "break_glass",
    ];
    for spec in catalog().filter(|s| is_mcp_exposed(s)) {
        assert_eq!(spec.effect, ToolEffect::Read, "{} must be read-only", spec.name);
        let lower_name = spec.name.to_ascii_lowercase();
        let lower_mod = spec.module.to_ascii_lowercase();
        for needle in forbidden {
            assert!(!lower_name.contains(needle), "MCP exposed forbidden tool {}", spec.name);
            assert!(
                !lower_mod.contains(needle),
                "MCP exposed forbidden module {}",
                spec.module
            );
        }
    }
}
