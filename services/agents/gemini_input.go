package agents

import (
	"bytes"
	"encoding/json"
	"strings"
)

// callState tracks the tool calls and results seen while building the input.
type callState struct {
	calls   map[string]string
	results map[string]bool
}

// interactionInput converts turns to Interactions steps plus the joined system instruction.
func interactionInput(turns []Turn) ([]any, string, error) {
	state := &callState{calls: map[string]string{}, results: map[string]bool{}}
	input, system, err := buildInput(turns, state)
	if err != nil {
		return nil, "", err
	}

	return input, strings.Join(system, "\n\n"), state.validate(len(input))
}

func buildInput(turns []Turn, state *callState) ([]any, []string, error) {
	input, system := []any{}, []string{}
	for _, turn := range turns {
		var err error
		if turn.Kind == TurnMessage && turn.Role == RoleSystem {
			system = append(system, turn.Content)
		} else {
			input, err = appendTurn(input, turn, state)
		}
		if err != nil {
			return nil, nil, err
		}
	}

	return input, system, nil
}

// validate requires every call answered and a non-empty input.
func (s *callState) validate(inputs int) error {
	if err := s.allAnswered(); err != nil {
		return err
	}
	if inputs == 0 {
		return New(ErrRequestInvalid)
	}

	return nil
}

func (s *callState) allAnswered() error {
	for id := range s.calls {
		if !s.results[id] {
			return New(ErrInvalidResponse)
		}
	}

	return nil
}

func appendTurn(input []any, turn Turn, state *callState) ([]any, error) {
	switch turn.Kind {
	case TurnMessage:
		return appendMessage(input, turn)
	case TurnAssistantCall:
		return appendToolCalls(input, turn, state)
	default:
		return appendToolResult(input, turn, state)
	}
}

func appendMessage(input []any, turn Turn) ([]any, error) {
	content, err := messageContent(turn)
	if err != nil {
		return nil, err
	}
	kind := "user_input"
	if turn.Role == RoleAssistant {
		kind = "model_output"
	}

	return append(input, map[string]any{"type": kind, "content": content}), nil
}

func appendToolCalls(input []any, turn Turn, state *callState) ([]any, error) {
	continuation := turn.Continuation
	if continuation == nil || continuation.Provider != "gemini" || strings.TrimSpace(continuation.Model) == "" || len(turn.Calls) == 0 {
		return nil, New(ErrContinuationMismatch)
	}
	if err := state.record(turn.Calls, rawFunctionCalls(continuation.Opaque)); err != nil {
		return nil, err
	}
	// The provider-owned steps are appended exactly as received so thought signatures survive.
	for _, step := range continuation.Opaque {
		input = append(input, step)
	}

	return input, nil
}

// record checks the calls against the continuation's own function_call steps.
func (s *callState) record(calls []ToolCall, raw map[string]string) error {
	if len(raw) != len(calls) {
		return New(ErrInvalidResponse)
	}
	for _, call := range calls {
		_, duplicate := s.calls[call.ID]
		if name, ok := raw[call.ID]; !ok || name != call.Name || duplicate {
			return New(ErrInvalidResponse)
		}
		s.calls[call.ID] = call.Name
	}

	return nil
}

// rawFunctionCalls maps id to name for the function_call steps of the opaque continuation.
func rawFunctionCalls(opaque []json.RawMessage) map[string]string {
	calls := map[string]string{}
	for _, step := range opaque {
		var parsed struct {
			Type string `json:"type"`
			ID   string `json:"id"`
			Name string `json:"name"`
		}
		if json.Unmarshal(step, &parsed) == nil && parsed.Type == "function_call" && parsed.ID != "" && parsed.Name != "" {
			calls[parsed.ID] = parsed.Name
		}
	}

	return calls
}

func appendToolResult(input []any, turn Turn, state *callState) ([]any, error) {
	name, known := state.calls[turn.CallID]
	if !known || name != turn.Name || state.results[turn.CallID] {
		return nil, New(ErrInvalidResponse)
	}
	state.results[turn.CallID] = true
	var compact bytes.Buffer
	if err := json.Compact(&compact, turn.Result); err != nil {
		compact.WriteString("null")
	}

	return append(input, map[string]any{
		"type": "function_result", "name": turn.Name, "call_id": turn.CallID,
		"result": []map[string]any{{"type": "text", "text": compact.String()}},
	}), nil
}

// continuationModel pins a run to the model that issued its tool calls.
func continuationModel(turns []Turn) (string, error) {
	pinned := ""
	for _, turn := range turns {
		if turn.Kind != TurnAssistantCall {
			continue
		}
		c := turn.Continuation
		if c == nil || c.Provider != "gemini" || strings.TrimSpace(c.Model) == "" || (pinned != "" && pinned != c.Model) {
			return "", New(ErrContinuationMismatch)
		}
		pinned = c.Model
	}

	return pinned, nil
}
