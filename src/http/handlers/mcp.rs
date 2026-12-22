//! HTTP handler for stateless `POST /mcp` JSON-RPC 2.0 endpoint (#397, ADR 0084).

use http::StatusCode;
use laravel::config::Section;
use laravel::http::IntoResponse;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};

use crate::config::services::McpServer;
use crate::models::Firm;
use crate::services::mcp::origin::is_origin_allowed;
use crate::services::mcp::protocol::{McpDispatchResult, dispatch, resolve_header_version};
use crate::services::mcp::{DEFAULT_PROTOCOL_VERSION, MCP_PROTOCOL_HEADER};
use crate::services::public_api::{
    AuthenticatedToken, MCP_READ_SCOPE, PublicApiRateLimitOverride, authenticate_bearer, touch_last_used,
};

/// `POST /mcp` — stateless JSON-RPC 2.0 MCP server (read-only, off by default per firm).
pub async fn handle(
    rate_override: Inject<PublicApiRateLimitOverride>,
    mcp_config: Section<McpServer>,
    request: Request,
) -> laravel::Result<Response> {
    if !origin_permitted(&request, &mcp_config) {
        return Ok(error_response(
            StatusCode::FORBIDDEN,
            DEFAULT_PROTOCOL_VERSION,
            "Origem não permitida para o servidor MCP.",
        ));
    }
    let header_version = match resolve_header_version(request.header(MCP_PROTOCOL_HEADER)) {
        Ok(version) => version,
        Err(rejected) => return Ok(into_http_response(rejected)),
    };
    let version = header_version.unwrap_or(DEFAULT_PROTOCOL_VERSION);

    let Some(auth) = authenticate_request(&request).await? else {
        return Ok(error_response(
            StatusCode::UNAUTHORIZED,
            version,
            "Token de acesso pessoal ausente, inválido, expirado ou revogado.",
        ));
    };
    if let Some(throttled) = check_rate_limits(&rate_override, &auth, version).await? {
        return Ok(throttled);
    }
    if let Some(denied) = check_scope_and_opt_in(&auth, version).await? {
        return Ok(denied);
    }

    touch_last_used(auth.firm_id, auth.token_id).await?;
    let raw_body = request.content().or_abort(400)?;
    let outcome = Box::pin(dispatch(&auth, header_version, raw_body.as_ref())).await?;
    Ok(into_http_response(outcome))
}

fn origin_permitted(request: &Request, mcp_config: &McpServer) -> bool {
    let config = laravel::config();
    is_origin_allowed(
        request.header("origin"),
        config.app.url.as_str(),
        &mcp_config.allowed_origins,
    )
}

async fn authenticate_request(request: &Request) -> laravel::Result<Option<AuthenticatedToken>> {
    let Some(raw_token) = extract_bearer(request) else {
        return Ok(None);
    };
    authenticate_bearer(raw_token).await
}

fn extract_bearer(request: &Request) -> Option<&str> {
    let header = request.header("authorization")?;
    let (scheme, token) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = token.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

async fn check_rate_limits(
    rate_override: &PublicApiRateLimitOverride,
    auth: &AuthenticatedToken,
    version: &'static str,
) -> laravel::Result<Option<Response>> {
    let (per_token, per_firm) = rate_override.limits();
    let token_key = format!("pat:token:{}", auth.token_id);
    if let Err(throttled) = rate_limit::attempt(&token_key, Limit::per_minute(per_token)).await? {
        return Ok(Some(throttled_response(
            throttled.retry_after().as_secs().max(1),
            version,
        )));
    }
    let firm_key = format!("pat:firm:{}", auth.firm_id);
    if let Err(throttled) = rate_limit::attempt(&firm_key, Limit::per_minute(per_firm)).await? {
        return Ok(Some(throttled_response(
            throttled.retry_after().as_secs().max(1),
            version,
        )));
    }
    Ok(None)
}

fn throttled_response(retry_after_secs: u64, version: &'static str) -> Response {
    error_response(
        StatusCode::TOO_MANY_REQUESTS,
        version,
        "Limite de requisições excedido. Tente novamente em instantes.",
    )
    .with_header("retry-after", retry_after_secs.to_string())
}

async fn check_scope_and_opt_in(auth: &AuthenticatedToken, version: &'static str) -> laravel::Result<Option<Response>> {
    if !auth.has_scope(MCP_READ_SCOPE) {
        return Ok(Some(error_response(
            StatusCode::FORBIDDEN,
            version,
            "Token sem o escopo obrigatório mcp:read.",
        )));
    }
    let enabled = Firm::find(auth.firm_id).await?.is_some_and(|firm| firm.mcp_enabled);
    if !enabled {
        return Ok(Some(error_response(
            StatusCode::FORBIDDEN,
            version,
            "O servidor MCP está desativado para este escritório.",
        )));
    }
    Ok(None)
}

fn into_http_response(outcome: McpDispatchResult) -> Response {
    let response = match outcome.body {
        Some(body) => (outcome.status, Json(body)).into_response(),
        None => outcome.status.into_response(),
    };
    with_mcp_headers(response, outcome.protocol_version)
}

fn error_response(status: StatusCode, version: &'static str, message: &str) -> Response {
    let body: Value = json!({ "error": message });
    with_mcp_headers((status, Json(body)).into_response(), version)
}

fn with_mcp_headers(response: Response, version: &'static str) -> Response {
    response
        .with_header("cache-control", "private, no-store")
        .with_header(MCP_PROTOCOL_HEADER, version)
}
