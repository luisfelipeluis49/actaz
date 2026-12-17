package piiredaction

import (
	"github.com/luisfelipeluis49/actaz/services/agents"
)

// Walk order is fixed (turns in sequence; content, then text parts, then call
// arguments) so numbering is identical on every call and in a later job that
// rebuilds the map from the stored real text.
func redactRequest(request *agents.CompletionRequest, m *PlaceholderMap) *agents.CompletionRequest {
	turns := make([]agents.Turn, len(request.Turns))
	for i, turn := range request.Turns {
		turns[i] = redactTurn(turn, m)
	}

	return &agents.CompletionRequest{Tier: request.Tier, Turns: turns, Tools: request.Tools, Options: request.Options}
}

func redactTurn(turn agents.Turn, m *PlaceholderMap) agents.Turn {
	out := turn
	switch turn.Kind {
	case agents.TurnMessage:
		out.Content = Redact(turn.Content, m)
		out.Parts = redactParts(turn.Parts, m)
	case agents.TurnAssistantCall:
		out.Content = Redact(turn.Content, m)
		out.Calls = redactCalls(turn.Calls, m)
		// Continuation data is provider-owned and opaque: passed through byte for byte.
	case agents.TurnToolResult:
		out.Result = redactValue(turn.Result, m)
	}

	return out
}

// redactParts redacts text parts only: media bytes and file URIs cannot be
// redacted by a text gate (ADR 0075).
func redactParts(parts []agents.Part, m *PlaceholderMap) []agents.Part {
	out := make([]agents.Part, len(parts))
	for i, part := range parts {
		out[i] = part
		if part.Type == agents.PartText {
			out[i].Text = Redact(part.Text, m)
		}
	}

	return out
}

func redactCalls(calls []agents.ToolCall, m *PlaceholderMap) []agents.ToolCall {
	out := make([]agents.ToolCall, len(calls))
	for i, call := range calls {
		out[i] = agents.ToolCall{ID: call.ID, Name: call.Name, Arguments: redactValue(call.Arguments, m)}
	}

	return out
}

// redactValue sends every string value and object key through Redact.
func redactValue(value []byte, m *PlaceholderMap) []byte {
	return mapStrings(value, func(text string) string { return Redact(text, m) })
}

// restoreValue turns placeholders in string values and keys into the original
// text before a tool sees the arguments.
func restoreValue(value []byte, m *PlaceholderMap) []byte {
	return mapStrings(value, func(text string) string { return Restore(text, m) })
}

// restoreCompletion restores content, citations and tool-call arguments in
// place. jsonMode escapes the originals so structured output stays valid JSON.
func restoreCompletion(completion *agents.Completion, m *PlaceholderMap, jsonMode bool) {
	completion.Content = restoreWith(completion.Content, m, jsonMode)
	for i, citation := range completion.Citations {
		completion.Citations[i] = restoreWith(citation, m, false)
	}
	for i := range completion.ToolCalls {
		completion.ToolCalls[i].Arguments = restoreValue(completion.ToolCalls[i].Arguments, m)
	}
}
