use app::config::services::McpServer;
use app::http::handlers::mcp::{MAX_MCP_BODY_BYTES, handle_raw};
use app::services::mcp::DEFAULT_PROTOCOL_VERSION;
use app::services::public_api::PublicApiRateLimitOverride;
use axum::body::Body;
use http::HeaderValue;
use laravel::db;
use laravel::testing::prelude::*;

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_user};

use super::{enable_mcp, issue_mcp_bearer, mcp_rpc, mcp_tool_call};

#[laravel::test]
async fn mcp_rejects_invalid_json_batch_notifications_and_non_string_version(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let bad_json = app
        .post("/mcp")
        .header("Authorization", &bearer)
        .header("Content-Type", "application/json")
        .body("{not valid json")
        .await;
    bad_json.assert_status(400);
    assert_eq!(bad_json.header("cache-control"), Some("private, no-store"));
    assert_eq!(bad_json.header("mcp-protocol-version"), Some(DEFAULT_PROTOCOL_VERSION));
    assert_eq!(bad_json.json()["error"]["code"], -32700);

    let batch = mcp_rpc(&app, &bearer, json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }])).await;
    batch.assert_status(400);
    assert_eq!(batch.json()["error"]["code"], -32600);

    let cancelled = mcp_rpc(
        &app,
        &bearer,
        json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 1 } }),
    )
    .await;
    cancelled.assert_status(202);
    assert!(cancelled.text().is_empty());

    assert_missing_id_and_non_string_version(&app, &bearer).await;
    Ok(())
}

async fn assert_missing_id_and_non_string_version(app: &Application, bearer: &str) {
    let no_id = mcp_rpc(app, bearer, json!({ "jsonrpc": "2.0", "method": "tools/list" })).await;
    no_id.assert_status(400);
    assert_eq!(no_id.json()["error"]["code"], -32600);

    let non_string_ver = mcp_rpc(
        app,
        bearer,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": 123 } }),
    )
    .await;
    non_string_ver.assert_status(400);
    assert_eq!(non_string_ver.json()["error"]["code"], -32602);
}

#[laravel::test]
async fn mcp_rejects_duplicate_and_non_ascii_origin_and_protocol_headers(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;
    let app_origin = laravel::config().app.url.trim_end_matches('/').to_string();

    let dup_origin = raw_post(
        &bearer,
        &[("origin", app_origin.as_bytes()), ("origin", b"https://evil.example")],
    );
    assert_raw_status(dup_origin, 403).await?;

    let non_ascii_origin = raw_post(&bearer, &[("origin", b"https://\xff.example")]);
    assert_raw_status(non_ascii_origin, 403).await?;

    let dup_version = raw_post(
        &bearer,
        &[
            ("mcp-protocol-version", b"2026-07-28"),
            ("mcp-protocol-version", b"2025-11-25"),
        ],
    );
    assert_raw_status(dup_version, 400).await?;

    let non_ascii_version = raw_post(&bearer, &[("mcp-protocol-version", b"2026-\xff-28")]);
    assert_raw_status(non_ascii_version, 400).await?;
    Ok(())
}

fn raw_post(bearer: &str, extra_headers: &[(&str, &[u8])]) -> http::Request<Body> {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("authorization", bearer)
        .header("content-type", "application/json");
    let headers = builder.headers_mut().expect("request headers");
    for (name, bytes) in extra_headers {
        let key = http::header::HeaderName::from_bytes(name.as_bytes()).expect("header name");
        let val = HeaderValue::from_bytes(bytes).expect("header bytes");
        headers.append(key, val);
    }
    builder
        .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
        .expect("raw request")
}

async fn assert_raw_status(request: http::Request<Body>, expected: u16) -> laravel::Result<()> {
    let rate = PublicApiRateLimitOverride::default();
    let cfg = McpServer {
        allowed_origins: String::new(),
    };
    let response = handle_raw(&rate, &cfg, request).await?;
    let http_resp = laravel::http::IntoResponse::into_response(response);
    assert_eq!(http_resp.status().as_u16(), expected);
    assert_eq!(
        http_resp.headers().get("cache-control").and_then(|v| v.to_str().ok()),
        Some("private, no-store")
    );
    assert!(http_resp.headers().get("mcp-protocol-version").is_some());
    Ok(())
}

#[laravel::test]
async fn mcp_rejects_oversized_json_and_unauthenticated_multipart_with_413(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let oversized = vec![b'a'; MAX_MCP_BODY_BYTES + 1024];
    let multipart = app
        .post("/mcp")
        .header("Content-Type", "multipart/form-data; boundary=----actaz")
        .body(oversized.clone())
        .await;
    multipart.assert_status(413);
    assert_eq!(multipart.header("cache-control"), Some("private, no-store"));
    assert_eq!(multipart.header("mcp-protocol-version"), Some(DEFAULT_PROTOCOL_VERSION));

    let large_json = app
        .post("/mcp")
        .header("Authorization", &bearer)
        .header("Content-Type", "application/json")
        .body(oversized)
        .await;
    large_json.assert_status(413);
    assert_eq!(large_json.header("cache-control"), Some("private, no-store"));
    assert_eq!(
        large_json.header("mcp-protocol-version"),
        Some(DEFAULT_PROTOCOL_VERSION)
    );
    Ok(())
}

#[laravel::test]
async fn mcp_rejects_soft_deleted_user_and_blocks_mcp_token_on_api_v1_me(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;

    let member = member_with_permissions(&firm, &["law.cases.view"]).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &member).await?;

    app.get("/api/v1/me")
        .header("Authorization", &bearer)
        .await
        .assert_forbidden();

    db::query!("UPDATE users SET deleted_at = NOW() WHERE id = {member.id}")
        .update()
        .await?;
    mcp_rpc(&app, &bearer, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn mcp_excludes_external_connector_and_gates_case_tools_on_cases_view(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, admin_bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let admin_tools = mcp_rpc(
        &app,
        &admin_bearer,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await;
    admin_tools.assert_ok();
    let admin_names = tool_names(&admin_tools.json());
    assert!(!admin_names.contains(&"buscar_arquivos_externos".to_string()));

    let ext_call = mcp_tool_call(
        &app,
        &admin_bearer,
        "buscar_arquivos_externos",
        json!({ "query": "doc" }),
    )
    .await;
    ext_call.assert_ok();
    assert_eq!(ext_call.json()["error"]["code"], -32602);

    let fin_only = member_with_permissions(&firm, &["finance.view"]).await?;
    let (_, fin_bearer) = issue_mcp_bearer(firm.id, &fin_only).await?;
    let fin_tools = mcp_rpc(
        &app,
        &fin_bearer,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    fin_tools.assert_ok();
    let fin_names = tool_names(&fin_tools.json());
    assert!(fin_names.contains(&"resumo_financeiro".to_string()));
    assert!(!fin_names.contains(&"get_case_financial_summary".to_string()));
    Ok(())
}

fn tool_names(body: &serde_json::Value) -> Vec<String> {
    body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}
