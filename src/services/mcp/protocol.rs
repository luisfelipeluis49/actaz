//! Stateless JSON-RPC 2.0 protocol dispatcher for ActaZ MCP (#397, ADR 0084).
//!
//! Supports protocol revisions `2026-07-28` (`server/discover`), `2025-11-25`, and `2025-06-18`
//! (`initialize` + `notifications/initialized`), plus `ping`, `tools/list`, and `tools/call`.

use http::StatusCode;
use serde_json::{Value, json};

use crate::services::public_api::AuthenticatedToken;

use super::catalog::list_tools_for;
use super::execute::{ToolCallReply, execute_read_tool, load_live_caller};
use super::{DEFAULT_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS};

const SERVER_NAME: &str = "actaz-mcp";
const SERVER_TITLE: &str = "ActaZ MCP (Somente Leitura)";
const SERVER_INSTRUCTIONS: &str = "Servidor MCP somente leitura do ActaZ. As ferramentas respeitam as permissões \
    ativas do usuário autenticado e nunca retornam processos em segredo de justiça.";

pub struct McpDispatchResult {
    pub status: StatusCode,
    pub protocol_version: &'static str,
    pub body: Option<Value>,
}

/// Validates the optional `MCP-Protocol-Version` HTTP header.
/// `None` means the header was absent; `Some("")` or any unsupported value is rejected with HTTP 400.
pub fn resolve_header_version(header: Option<&str>) -> Result<Option<&'static str>, McpDispatchResult> {
    let Some(raw) = header else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let Some(version) = supported_version(trimmed) else {
        return Err(unsupported_version_response(Value::Null));
    };
    Ok(Some(version))
}

fn supported_version(raw: &str) -> Option<&'static str> {
    SUPPORTED_PROTOCOL_VERSIONS.iter().copied().find(|v| *v == raw)
}

/// Parses and dispatches one JSON-RPC 2.0 request payload for an authenticated MCP caller.
pub async fn dispatch(
    auth: &AuthenticatedToken,
    header_version: Option<&'static str>,
    raw_body: &[u8],
) -> laravel::Result<McpDispatchResult> {
    let negotiated = header_version.unwrap_or(DEFAULT_PROTOCOL_VERSION);
    let Ok(payload) = serde_json::from_slice::<Value>(raw_body) else {
        return Ok(jsonrpc_error_status(
            StatusCode::BAD_REQUEST,
            negotiated,
            Value::Null,
            -32700,
            "JSON inválido na requisição MCP.",
            None,
        ));
    };
    let Some(envelope) = parse_envelope(&payload) else {
        return Ok(jsonrpc_error_status(
            StatusCode::BAD_REQUEST,
            negotiated,
            Value::Null,
            -32600,
            "Envelope JSON-RPC 2.0 inválido.",
            None,
        ));
    };
    if envelope.is_notification {
        return Ok(handle_notification(negotiated, envelope.method));
    }
    dispatch_method(
        auth,
        header_version,
        negotiated,
        envelope.id,
        envelope.method,
        envelope.params,
    )
    .await
}

struct JsonRpcEnvelope<'a> {
    id: Value,
    is_notification: bool,
    method: &'a str,
    params: &'a Value,
}

fn handle_notification(negotiated: &'static str, method: &str) -> McpDispatchResult {
    if method.starts_with("notifications/") {
        return McpDispatchResult {
            status: StatusCode::ACCEPTED,
            protocol_version: negotiated,
            body: None,
        };
    }
    jsonrpc_error_status(
        StatusCode::BAD_REQUEST,
        negotiated,
        Value::Null,
        -32600,
        "Requisições JSON-RPC que não são notificações devem informar o campo id.",
        None,
    )
}

async fn dispatch_method(
    auth: &AuthenticatedToken,
    header_version: Option<&'static str>,
    negotiated: &'static str,
    id: Value,
    method: &str,
    params: &Value,
) -> laravel::Result<McpDispatchResult> {
    match method {
        m if m.starts_with("notifications/") => Ok(McpDispatchResult {
            status: StatusCode::ACCEPTED,
            protocol_version: negotiated,
            body: None,
        }),
        "ping" => Ok(jsonrpc_ok(negotiated, id, json!({}))),
        "server/discover" => Ok(jsonrpc_ok(negotiated, id, server_descriptor(negotiated))),
        "initialize" => Ok(handle_initialize(header_version, id, params)),
        "tools/list" => handle_tools_list(auth, negotiated, id).await,
        "tools/call" => handle_tools_call(auth, negotiated, id, params).await,
        _ => Ok(jsonrpc_error_status(
            StatusCode::OK,
            negotiated,
            id,
            -32601,
            "Método não encontrado.",
            None,
        )),
    }
}

fn parse_envelope(payload: &Value) -> Option<JsonRpcEnvelope<'_>> {
    let obj = payload.as_object()?;
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return None;
    }
    let method = obj.get("method").and_then(Value::as_str)?;
    if method.trim().is_empty() {
        return None;
    }
    let is_notification = !obj.contains_key("id");
    let id = match obj.get("id") {
        None | Some(Value::Null) => Value::Null,
        Some(v @ Value::String(_)) | Some(v @ Value::Number(_)) => v.clone(),
        Some(_) => return None,
    };
    let params = obj.get("params").unwrap_or(&Value::Null);
    if !params.is_null() && !params.is_object() {
        return None;
    }
    Some(JsonRpcEnvelope {
        id,
        is_notification,
        method,
        params,
    })
}

fn handle_initialize(header_version: Option<&'static str>, id: Value, params: &Value) -> McpDispatchResult {
    let negotiated = match params.get("protocolVersion") {
        None => header_version.unwrap_or(DEFAULT_PROTOCOL_VERSION),
        Some(Value::String(raw)) => match supported_version(raw.trim()) {
            Some(v) => v,
            None => return unsupported_version_response(id),
        },
        Some(_) => {
            return jsonrpc_error_status(
                StatusCode::BAD_REQUEST,
                DEFAULT_PROTOCOL_VERSION,
                id,
                -32602,
                "protocolVersion deve ser uma string de versão suportada.",
                Some(json!({ "supported": SUPPORTED_PROTOCOL_VERSIONS })),
            );
        }
    };
    jsonrpc_ok(negotiated, id, server_descriptor(negotiated))
}

fn server_descriptor(protocol_version: &'static str) -> Value {
    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": { "listChanged": false }
        },
        "serverInfo": {
            "name": SERVER_NAME,
            "title": SERVER_TITLE,
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": SERVER_INSTRUCTIONS
    })
}

async fn handle_tools_list(
    auth: &AuthenticatedToken,
    protocol_version: &'static str,
    id: Value,
) -> laravel::Result<McpDispatchResult> {
    let Some((_user, permissions)) = load_live_caller(auth).await? else {
        return Ok(jsonrpc_error_status(
            StatusCode::UNAUTHORIZED,
            protocol_version,
            id,
            -32001,
            "Token sem associação ativa no escritório.",
            None,
        ));
    };
    let tools = list_tools_for(&permissions);
    Ok(jsonrpc_ok(protocol_version, id, json!({ "tools": tools })))
}

async fn handle_tools_call(
    auth: &AuthenticatedToken,
    protocol_version: &'static str,
    id: Value,
    params: &Value,
) -> laravel::Result<McpDispatchResult> {
    let Some((name, arguments)) = parse_tool_call_params(params) else {
        let msg = "Parâmetros inválidos para tools/call: informe name (string) e arguments (objeto).";
        return Ok(jsonrpc_error_status(
            StatusCode::OK,
            protocol_version,
            id,
            -32602,
            msg,
            None,
        ));
    };
    let Some((user, permissions)) = load_live_caller(auth).await? else {
        return Ok(unauthorized_caller_response(protocol_version, id));
    };
    let reply = execute_read_tool(auth, &user, &permissions, name, &arguments).await?;
    Ok(format_tool_reply(protocol_version, id, reply))
}

fn format_tool_reply(protocol_version: &'static str, id: Value, reply: ToolCallReply) -> McpDispatchResult {
    match reply {
        ToolCallReply::ProtocolError { code, message } => {
            jsonrpc_error_status(StatusCode::OK, protocol_version, id, code, message, None)
        }
        ToolCallReply::Result {
            structured_content,
            is_error,
        } => jsonrpc_ok(protocol_version, id, tool_result_payload(structured_content, is_error)),
    }
}

fn unauthorized_caller_response(protocol_version: &'static str, id: Value) -> McpDispatchResult {
    jsonrpc_error_status(
        StatusCode::UNAUTHORIZED,
        protocol_version,
        id,
        -32001,
        "Token sem associação ativa no escritório.",
        None,
    )
}

fn parse_tool_call_params(params: &Value) -> Option<(&str, Value)> {
    let obj = params.as_object()?;
    let name = obj.get("name").and_then(Value::as_str)?.trim();
    if name.is_empty() {
        return None;
    }
    let arguments = match obj.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return None,
    };
    Some((name, arguments))
}

fn tool_result_payload(structured_content: Value, is_error: bool) -> Value {
    let text = serde_json::to_string(&structured_content).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured_content,
        "isError": is_error
    })
}

fn unsupported_version_response(id: Value) -> McpDispatchResult {
    jsonrpc_error_status(
        StatusCode::BAD_REQUEST,
        DEFAULT_PROTOCOL_VERSION,
        id,
        -32600,
        "Versão de protocolo MCP não suportada.",
        Some(json!({ "supported": SUPPORTED_PROTOCOL_VERSIONS })),
    )
}

fn jsonrpc_ok(protocol_version: &'static str, id: Value, result: Value) -> McpDispatchResult {
    McpDispatchResult {
        status: StatusCode::OK,
        protocol_version,
        body: Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        })),
    }
}

fn jsonrpc_error_status(
    status: StatusCode,
    protocol_version: &'static str,
    id: Value,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> McpDispatchResult {
    let mut err = json!({ "code": code, "message": message });
    if let Some(extra) = data {
        err["data"] = extra;
    }
    McpDispatchResult {
        status,
        protocol_version,
        body: Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": err
        })),
    }
}
