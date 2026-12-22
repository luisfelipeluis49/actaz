use app::models::{ActivityLog, Firm};
use app::services::mcp::{PROTOCOL_2025_06_18, PROTOCOL_2025_11_25, PROTOCOL_2026_07_28};
use laravel::testing::prelude::*;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

use super::{enable_mcp, issue_mcp_bearer, mcp_rpc};

#[laravel::test]
async fn mcp_supports_discover_initialize_notifications_and_ping(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let discover = app
        .post("/mcp")
        .header("Authorization", &bearer)
        .header("MCP-Protocol-Version", PROTOCOL_2026_07_28)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover" }))
        .await;
    discover.assert_ok();
    assert_eq!(discover.header("cache-control"), Some("private, no-store"));
    assert_eq!(discover.header("mcp-protocol-version"), Some(PROTOCOL_2026_07_28));
    assert_eq!(discover.json()["result"]["protocolVersion"], PROTOCOL_2026_07_28);
    assert_eq!(discover.json()["result"]["serverInfo"]["name"], "actaz-mcp");

    assert_initialize_version(&app, &bearer, PROTOCOL_2025_11_25).await;
    assert_initialize_version(&app, &bearer, PROTOCOL_2025_06_18).await;

    let notified = app
        .post("/mcp")
        .header("Authorization", &bearer)
        .header("MCP-Protocol-Version", PROTOCOL_2025_11_25)
        .json(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await;
    notified.assert_status(202);
    assert_eq!(notified.header("cache-control"), Some("private, no-store"));

    let pong = mcp_rpc(&app, &bearer, json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" })).await;
    pong.assert_ok();
    assert_eq!(pong.json()["result"], json!({}));
    Ok(())
}

async fn assert_initialize_version(app: &Application, bearer: &str, version: &str) {
    let res = mcp_rpc(
        app,
        bearer,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "initialize",
            "params": { "protocolVersion": version, "capabilities": {} }
        }),
    )
    .await;
    res.assert_ok();
    assert_eq!(res.header("mcp-protocol-version"), Some(version));
    assert_eq!(res.json()["result"]["protocolVersion"], version);
}

#[laravel::test]
async fn mcp_rejects_unknown_method_wrong_version_and_bad_origin(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let unknown = mcp_rpc(
        &app,
        &bearer,
        json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
    )
    .await;
    unknown.assert_ok();
    assert_eq!(unknown.json()["error"]["code"], -32601);

    let bad_header = app
        .post("/mcp")
        .header("Authorization", &bearer)
        .header("MCP-Protocol-Version", "1999-01-01")
        .json(json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }))
        .await;
    bad_header.assert_status(400);

    let bad_init = mcp_rpc(
        &app,
        &bearer,
        json!({ "jsonrpc": "2.0", "id": 5, "method": "initialize", "params": { "protocolVersion": "2020-01-01" } }),
    )
    .await;
    bad_init.assert_status(400);

    assert_origin_guard(&app, &bearer).await;
    Ok(())
}

async fn assert_origin_guard(app: &Application, bearer: &str) {
    let bad_origin = app
        .post("/mcp")
        .header("Authorization", bearer)
        .header("Origin", "https://evil.example")
        .json(json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }))
        .await;
    bad_origin.assert_forbidden();
    assert_eq!(bad_origin.header("cache-control"), Some("private, no-store"));

    let null_origin = app
        .post("/mcp")
        .header("Authorization", bearer)
        .header("Origin", "null")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "ping" }))
        .await;
    null_origin.assert_forbidden();

    let app_origin = laravel::config().app.url.trim_end_matches('/').to_string();
    let ok_origin = app
        .post("/mcp")
        .header("Authorization", bearer)
        .header("Origin", &app_origin)
        .json(json!({ "jsonrpc": "2.0", "id": 8, "method": "ping" }))
        .await;
    ok_origin.assert_ok();
}

#[laravel::test]
async fn admin_opt_in_endpoint_requires_admin_and_acknowledgment(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let collab = seeded_user("colaborador@gammarogoncalves.com.br").await?;

    app.post("/adm/api/mcp")
        .acting_as(&collab)
        .json(json!({ "enabled": true, "acknowledged": true }))
        .await
        .assert_forbidden();

    app.post("/adm/api/mcp")
        .acting_as(&admin)
        .json(json!({ "enabled": true, "acknowledged": false }))
        .await
        .assert_status(422);

    app.post("/adm/api/mcp")
        .acting_as(&admin)
        .json(json!({ "enabled": true, "acknowledged": true }))
        .await
        .assert_redirect();

    let refreshed = Firm::find_or_fail(firm.id).await?;
    assert!(refreshed.mcp_enabled && refreshed.mcp_enabled_by == Some(admin.id) && refreshed.mcp_enabled_at.is_some());

    assert_mcp_inertia_prop(&app, &admin).await;

    app.post("/adm/api/mcp")
        .acting_as(&admin)
        .json(json!({ "enabled": false }))
        .await
        .assert_redirect();
    assert!(!Firm::find_or_fail(firm.id).await?.mcp_enabled);
    assert_mcp_toggle_audit(firm.id).await
}

async fn assert_mcp_inertia_prop(app: &Application, admin: &app::models::User) {
    app.get("/adm/api")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/PublicApi")
        .equals("mcp.enabled", true)
        .equals("mcp.endpoint_path", "/mcp")
        .equals("mcp.scope_key", "mcp:read");
}

async fn assert_mcp_toggle_audit(firm_id: i64) -> laravel::Result<()> {
    for action in ["mcp.enabled", "mcp.disabled"] {
        let logged = ActivityLog::query()
            .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq(action))
            .exists()
            .await?;
        assert!(logged, "expected {action} in activity_log");
    }
    Ok(())
}
