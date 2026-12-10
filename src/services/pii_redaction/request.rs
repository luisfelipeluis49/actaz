//! Redacts an outgoing [`CompletionRequest`] and restores the [`AgentCompletion`] that comes back.
//!
//! Walk order is fixed (turns in sequence; content, then text parts, then call arguments) so numbering
//! is identical on every call and in a later job that rebuilds the map from the stored real text.

use super::json::{redact_value, restore_value};
use super::map::{PlaceholderMap, redact, restore_with};
use crate::services::agents::{AgentCompletion, AgentMessage, AgentTurn, CompletionRequest, ContentPart, ToolCall};

pub(super) fn redact_request(request: &CompletionRequest, map: &mut PlaceholderMap) -> CompletionRequest {
    let turns = request.turns.iter().map(|turn| redact_turn(turn, map)).collect();
    CompletionRequest {
        turns,
        ..request.clone()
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
    let transform = |original: &str| {
        if json_mode {
            json_escape(original)
        } else {
            original.to_string()
        }
    };
    completion.content = restore_with(&completion.content, map, transform);
    for citation in &mut completion.citations {
        *citation = restore_with(citation, map, |original| original.to_string());
    }
    for call in &mut completion.tool_calls {
        call.arguments = restore_value(&call.arguments, map);
    }
}

fn json_escape(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap_or_default();
    quoted.trim_matches('"').to_string()
}
