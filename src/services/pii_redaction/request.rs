//! Redacts an outgoing [`CompletionRequest`] and restores the [`AgentCompletion`] that comes back.
//!
//! Walk order is fixed (turns in sequence; content, then text parts, then call arguments) so numbering
//! is identical on every call and in a later job that rebuilds the map from the stored real text.

use serde_json::{Map, Value};

use super::map::{PlaceholderMap, redact, restore, restore_with};
use crate::services::agents::{AgentCompletion, AgentMessage, AgentTurn, CompletionRequest, ContentPart, ToolCall};

pub(super) fn redact_request(request: &CompletionRequest, map: &mut PlaceholderMap) -> CompletionRequest {
    let turns = request.turns.iter().map(|turn| redact_turn(turn, map)).collect();
    CompletionRequest {
        tier: request.tier,
        turns,
        tools: request.tools.clone(),
        options: request.options.clone(),
    }
}

fn redact_turn(turn: &AgentTurn, map: &mut PlaceholderMap) -> AgentTurn {
    match turn {
        AgentTurn::Message(message) => AgentTurn::Message(redact_message(message, map)),
        AgentTurn::AssistantToolCalls {
            content,
            calls,
            continuation,
        } => AgentTurn::AssistantToolCalls {
            content: redact(content, map),
            calls: calls.iter().map(|call| redact_call(call, map)).collect(),
            // Provider-owned and opaque: passed through byte for byte.
            continuation: continuation.clone(),
        },
        AgentTurn::ToolResult { call_id, name, result } => AgentTurn::ToolResult {
            call_id: call_id.clone(),
            name: name.clone(),
            result: redact_value(result, map),
        },
    }
}

fn redact_message(message: &AgentMessage, map: &mut PlaceholderMap) -> AgentMessage {
    AgentMessage {
        role: message.role,
        content: redact(&message.content, map),
        parts: message.parts.iter().map(|part| redact_part(part, map)).collect(),
    }
}

/// Media bytes and file URIs cannot be redacted by a text gate (ADR 0075); only text parts are.
fn redact_part(part: &ContentPart, map: &mut PlaceholderMap) -> ContentPart {
    match part {
        ContentPart::Text { text } => ContentPart::Text {
            text: redact(text, map),
        },
        other => other.clone(),
    }
}

fn redact_call(call: &ToolCall, map: &mut PlaceholderMap) -> ToolCall {
    ToolCall {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments: redact_value(&call.arguments, map),
    }
}

/// Restores content, citations and tool-call arguments in place. `json_mode` escapes the originals so
/// structured output stays valid JSON. `continuation` is left untouched.
pub(super) fn restore_completion(completion: &mut AgentCompletion, map: &PlaceholderMap, json_mode: bool) {
    completion.content = restore_with(&completion.content, map, json_mode);
    for citation in &mut completion.citations {
        *citation = restore_with(citation, map, false);
    }
    for call in &mut completion.tool_calls {
        call.arguments = restore_value(&call.arguments, map);
    }
}

/// Every string value and object key goes through [`redact`]; numbers, booleans and null are kept.
pub(super) fn redact_value(value: &Value, map: &mut PlaceholderMap) -> Value {
    match value {
        Value::String(text) => Value::String(redact(text, map)),
        Value::Array(items) => Value::Array(items.iter().map(|item| redact_value(item, map)).collect()),
        Value::Object(fields) => Value::Object(redact_fields(fields, map)),
        other => other.clone(),
    }
}

fn redact_fields(fields: &Map<String, Value>, map: &mut PlaceholderMap) -> Map<String, Value> {
    fields
        .iter()
        .map(|(key, item)| (redact(key, map), redact_value(item, map)))
        .collect()
}

/// Placeholders in string values and keys become the original text before a tool sees the arguments.
pub(super) fn restore_value(value: &Value, map: &PlaceholderMap) -> Value {
    match value {
        Value::String(text) => Value::String(restore(text, map)),
        Value::Array(items) => Value::Array(items.iter().map(|item| restore_value(item, map)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (restore(key, map), restore_value(item, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}
