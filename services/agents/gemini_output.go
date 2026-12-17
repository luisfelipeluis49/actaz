package agents

import (
	"encoding/json"
	"strings"
)

type interactionStep struct {
	Type      string          `json:"type"`
	Content   json.RawMessage `json:"content"`
	ID        json.RawMessage `json:"id"`
	Name      json.RawMessage `json:"name"`
	Arguments json.RawMessage `json:"arguments"`
}

type interactionPayload struct {
	ID     string            `json:"id"`
	Model  string            `json:"model"`
	Status *string           `json:"status"`
	Steps  []json.RawMessage `json:"steps"`
	Usage  *json.RawMessage  `json:"usage"`
}

// parseCompletion converts an Interactions response to a Completion.
func parseCompletion(body []byte, headerRequestID, requestedModel string) (*Completion, error) {
	var payload interactionPayload
	if err := json.Unmarshal(body, &payload); err != nil || payload.Steps == nil {
		return nil, New(ErrInvalidResponse)
	}
	content, calls, err := readSteps(payload.Steps)
	if err != nil {
		return nil, err
	}
	if strings.TrimSpace(content) == "" && len(calls) == 0 {
		return nil, New(ErrInvalidResponse)
	}

	return buildCompletion(payload, content, calls, headerRequestID, requestedModel), nil
}

func buildCompletion(payload interactionPayload, content string, calls []ToolCall, header, requested string) *Completion {
	model := requested
	if payload.Model != "" {
		model = payload.Model
	}
	completion := &Completion{
		Content: strings.TrimSpace(content), Provider: "gemini", Model: model, ToolCalls: calls,
		Citations: []string{}, FinishReason: payload.Status, Usage: parseUsage(payload.Usage),
	}
	if len(calls) > 0 {
		completion.Continuation = &Continuation{Provider: "gemini", Model: model, Opaque: payload.Steps}
	}
	if payload.ID != "" {
		completion.RequestID = &payload.ID
	} else if header != "" {
		completion.RequestID = &header
	}

	return completion
}

func readSteps(steps []json.RawMessage) (string, []ToolCall, error) {
	var content strings.Builder
	calls := []ToolCall{}
	for _, raw := range steps {
		var step interactionStep
		if json.Unmarshal(raw, &step) != nil {
			continue
		}
		var err error
		if calls, err = readStep(&content, calls, step); err != nil {
			return "", nil, err
		}
	}

	return content.String(), calls, nil
}

func readStep(content *strings.Builder, calls []ToolCall, step interactionStep) ([]ToolCall, error) {
	switch step.Type {
	case "model_output":
		return calls, appendOutput(content, step.Content)
	case "function_call":
		call, err := readCall(step)

		return append(calls, call), err
	}

	return calls, nil
}

func appendOutput(out *strings.Builder, raw json.RawMessage) error {
	var text string
	if json.Unmarshal(raw, &text) == nil {
		out.WriteString(text)

		return nil
	}
	var parts []outputPart
	if json.Unmarshal(raw, &parts) != nil {
		return nil
	}

	return appendParts(out, parts)
}

type outputPart struct {
	Type string          `json:"type"`
	Text json.RawMessage `json:"text"`
}

func appendParts(out *strings.Builder, parts []outputPart) error {
	for _, part := range parts {
		var text string
		if part.Type != "text" {
			continue
		}
		if err := json.Unmarshal(part.Text, &text); err != nil {
			return New(ErrInvalidResponse)
		}
		out.WriteString(text)
	}

	return nil
}

func nonEmptyString(raw json.RawMessage) (string, bool) {
	var text string
	if json.Unmarshal(raw, &text) != nil || strings.TrimSpace(text) == "" {
		return "", false
	}

	return strings.TrimSpace(text), true
}

func readCall(step interactionStep) (ToolCall, error) {
	id, okID := nonEmptyString(step.ID)
	name, okName := nonEmptyString(step.Name)
	arguments := strings.TrimSpace(string(step.Arguments))
	if !okID || !okName || !strings.HasPrefix(arguments, "{") {
		return ToolCall{}, New(ErrInvalidResponse)
	}

	return ToolCall{ID: id, Name: name, Arguments: step.Arguments}, nil
}

// validateToolCalls rejects blank or duplicate ids and calls to undeclared tools.
func validateToolCalls(calls []ToolCall, definitions []ToolDefinition) error {
	declared := map[string]bool{}
	for _, tool := range definitions {
		declared[tool.Name] = true
	}
	seen := map[string]bool{}
	for _, call := range calls {
		if strings.TrimSpace(call.ID) == "" || seen[call.ID] || !declared[call.Name] {
			return New(ErrInvalidToolCalls)
		}
		seen[call.ID] = true
	}

	return nil
}

func parseUsage(raw *json.RawMessage) *TokenUsage {
	if raw == nil {
		return nil
	}
	var fields map[string]json.RawMessage
	_ = json.Unmarshal(*raw, &fields)

	return &TokenUsage{
		InputTokens:   pickCount(fields, "total_input_tokens", "input_tokens", "prompt_token_count"),
		OutputTokens:  pickCount(fields, "total_output_tokens", "output_tokens", "candidates_token_count"),
		ThoughtTokens: pickCount(fields, "total_thought_tokens", "thought_tokens"),
		TotalTokens:   pickCount(fields, "total_tokens", "total_token_count"),
	}
}

// pickCount returns the first of names that holds a non-negative integer.
func pickCount(fields map[string]json.RawMessage, names ...string) *uint64 {
	for _, name := range names {
		var value uint64
		if json.Unmarshal(fields[name], &value) == nil {
			return &value
		}
	}

	return nil
}
