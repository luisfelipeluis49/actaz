//! HTTP handler for stateless `POST /mcp` JSON-RPC 2.0 endpoint (#397, ADR 0084).
//!
//! Extracts the raw `http::Request<axum::body::Body>` so origin, protocol-version, size, Bearer PAT,
//! rate-limit, scope, and firm opt-in checks all run strictly on headers before reading at most 256 KiB
//! of JSON body bytes (never invoking Laravel's multipart upload parser or pre-handler JSON abort).

use axum::body::{Body, HttpBody};
use axum::extract::FromRequest;
use http::{HeaderMap, StatusCode};
use http_body_util::{BodyExt, Limited};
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

pub const MAX_MCP_BODY_BYTES: usize = 256 * 1024;

pub struct RawMcpRequest(http::Request<Body>);

impl<S: Send + Sync> FromRequest<S> for RawMcpRequest {
    type Rejection = laravel::Error;

    async fn from_request(request: http::Request<Body>, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(request))
    }
}

enum SingleAsciiHeader<'a> {
    Absent,
    Single(&'a str),
    Invalid,
}

fn inspect_single_ascii_header<'a>(headers: &'a HeaderMap, name: &str) -> SingleAsciiHeader<'a> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return SingleAsciiHeader::Absent;
    };
    if values.next().is_some() {
        return SingleAsciiHeader::Invalid;
    }
    match first.to_str() {
        Ok(text) => SingleAsciiHeader::Single(text),
        Err(_) => SingleAsciiHeader::Invalid,
    }
}

/// `POST /mcp` — stateless JSON-RPC 2.0 MCP server (read-only, off by default per firm).
pub async fn handle(
    rate_override: Inject<PublicApiRateLimitOverride>,
    mcp_config: Section<McpServer>,
    RawMcpRequest(request): RawMcpRequest,
) -> laravel::Result<Response> {
    handle_raw(&rate_override, &mcp_config, request).await
}

/// Core raw HTTP handler (public so integration tests can exercise duplicate and non-ASCII raw headers).
pub async fn handle_raw(
    rate_override: &PublicApiRateLimitOverride,
    mcp_config: &McpServer,
    request: http::Request<Body>,
) -> laravel::Result<Response> {
    let (parts, body) = request.into_parts();
    if !origin_permitted(&parts.headers, mcp_config) {
        return Ok(error_response(
            StatusCode::FORBIDDEN,
            DEFAULT_PROTOCOL_VERSION,
            "Origem não permitida para o servidor MCP.",
        ));
    }
    let header_version = match inspect_protocol_header(&parts.headers) {
        Ok(version) => version,
        Err(rejected) => return Ok(into_http_response(rejected)),
    };
    let version = header_version.unwrap_or(DEFAULT_PROTOCOL_VERSION);

    if body_exceeds_limit(&parts.headers, &body) {
        return Ok(payload_too_large_response(version));
    }
    let Some(auth) = authenticate_headers(&parts.headers).await? else {
        return Ok(error_response(
            StatusCode::UNAUTHORIZED,
            version,
            "Token de acesso pessoal ausente, inválido, expirado ou revogado.",
        ));
    };
    dispatch_authenticated(rate_override, &auth, header_version, version, body).await
}

async fn dispatch_authenticated(
    rate_override: &PublicApiRateLimitOverride,
    auth: &AuthenticatedToken,
    header_version: Option<&'static str>,
    version: &'static str,
    body: Body,
) -> laravel::Result<Response> {
    if let Some(throttled) = check_rate_limits(rate_override, auth, version).await? {
        return Ok(throttled);
    }
    if let Some(denied) = check_scope_and_opt_in(auth, version).await? {
        return Ok(denied);
    }
    let Ok(raw_body) = read_limited_body(body).await else {
        return Ok(payload_too_large_response(version));
    };

    touch_last_used(auth.firm_id, auth.token_id).await?;
    let outcome = Box::pin(dispatch(auth, header_version, &raw_body)).await?;
    Ok(into_http_response(outcome))
}

fn origin_permitted(headers: &HeaderMap, mcp_config: &McpServer) -> bool {
    let config = laravel::config();
    match inspect_single_ascii_header(headers, "origin") {
        SingleAsciiHeader::Absent => true,
        SingleAsciiHeader::Invalid => false,
        SingleAsciiHeader::Single(value) => {
            is_origin_allowed(Some(value), config.app.url.as_str(), &mcp_config.allowed_origins)
        }
    }
}

fn inspect_protocol_header(headers: &HeaderMap) -> Result<Option<&'static str>, McpDispatchResult> {
    match inspect_single_ascii_header(headers, MCP_PROTOCOL_HEADER) {
        SingleAsciiHeader::Absent => Ok(None),
        SingleAsciiHeader::Invalid => resolve_header_version(Some("")),
        SingleAsciiHeader::Single(value) => resolve_header_version(Some(value)),
    }
}

fn body_exceeds_limit(headers: &HeaderMap, body: &Body) -> bool {
    let hinted = body.size_hint().lower() > MAX_MCP_BODY_BYTES as u64;
    let declared = headers
        .get(http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<usize>().ok())
        .is_some_and(|len| len > MAX_MCP_BODY_BYTES);
    hinted || declared
}

async fn read_limited_body(body: Body) -> Result<Vec<u8>, ()> {
    let collected = Limited::new(body, MAX_MCP_BODY_BYTES).collect().await.map_err(|_| ())?;
    Ok(collected.to_bytes().to_vec())
}

async fn authenticate_headers(headers: &HeaderMap) -> laravel::Result<Option<AuthenticatedToken>> {
    let SingleAsciiHeader::Single(raw_header) = inspect_single_ascii_header(headers, "authorization") else {
        return Ok(None);
    };
    let Some((scheme, token)) = raw_header.split_once(' ') else {
        return Ok(None);
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Ok(None);
    }
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    authenticate_bearer(trimmed).await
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

fn payload_too_large_response(version: &'static str) -> Response {
    error_response(
        StatusCode::PAYLOAD_TOO_LARGE,
        version,
        "Corpo da requisição MCP excede o limite máximo de 256 KiB.",
    )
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
