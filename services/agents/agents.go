// Package agents holds the provider-agnostic LLM abstraction (ADR 0006): the
// request and response types, the Provider interface and the deterministic
// fake. The Gemini implementation lives in gemini.go and is only ever built by
// the redacting factory in services/piiredaction (ADR 0075).
package agents

import (
	"context"
	"encoding/json"
	"strconv"
)

// Role of a chat message.
type Role string

// Message roles.
const (
	RoleSystem    Role = "system"
	RoleUser      Role = "user"
	RoleAssistant Role = "assistant"
)

// Content part kinds (the Rust serde tag).
const (
	PartText     = "text"
	PartImage    = "image"
	PartDocument = "document"
	PartAudio    = "audio"
	PartVideo    = "video"
	PartFile     = "file"
)

// Part is one multimodal content part; only text parts can be redacted.
type Part struct {
	Type     string `json:"type"`
	Text     string `json:"text,omitempty"`
	MimeType string `json:"mime_type,omitempty"`
	Data     string `json:"data,omitempty"`
	URI      string `json:"uri,omitempty"`
}

// Message is a chat message with optional multimodal parts.
type Message struct {
	Role    Role   `json:"role"`
	Content string `json:"content"`
	Parts   []Part `json:"parts,omitempty"`
}

// ToolCall is a model-requested function call; Arguments is a JSON document.
type ToolCall struct {
	ID        string          `json:"id"`
	Name      string          `json:"name"`
	Arguments json.RawMessage `json:"arguments"`
}

// ToolDefinition declares a tool the model may call.
type ToolDefinition struct {
	Name        string          `json:"name"`
	Description string          `json:"description"`
	Parameters  json.RawMessage `json:"parameters"`
}

// Continuation is provider-owned opaque data bound to a provider and model.
type Continuation struct {
	Provider string            `json:"provider"`
	Model    string            `json:"model"`
	Opaque   []json.RawMessage `json:"opaque"`
}

// Turn kinds (the Rust serde tag).
const (
	TurnMessage       = "message"
	TurnAssistantCall = "assistant_tool_calls"
	TurnToolResult    = "tool_result"
)

// Turn is one entry of the conversation: a message, the assistant's tool calls
// with their continuation, or a tool result.
type Turn struct {
	Kind         string          `json:"kind"`
	Role         Role            `json:"role,omitempty"`
	Content      string          `json:"content,omitempty"`
	Parts        []Part          `json:"parts,omitempty"`
	Calls        []ToolCall      `json:"calls,omitempty"`
	Continuation *Continuation   `json:"continuation,omitempty"`
	CallID       string          `json:"call_id,omitempty"`
	Name         string          `json:"name,omitempty"`
	Result       json.RawMessage `json:"result,omitempty"`
}

// MessageTurn wraps a plain text message.
func MessageTurn(role Role, content string) Turn {
	return Turn{Kind: TurnMessage, Role: role, Content: content}
}

// Tier selects a model class.
type Tier string

// Model tiers.
const (
	TierFast      Tier = "fast"
	TierBalanced  Tier = "balanced"
	TierReasoning Tier = "reasoning"
)

// Options tune one completion.
type Options struct {
	MaxOutputTokens  *uint32         `json:"max_output_tokens"`
	Temperature      *float32        `json:"temperature"`
	ThinkingLevel    *string         `json:"thinking_level"`
	ResponseMimeType *string         `json:"response_mime_type"`
	ResponseSchema   json.RawMessage `json:"response_schema"`
}

// WantsJSON reports whether structured JSON output was requested.
func (o Options) WantsJSON() bool {
	return o.ResponseMimeType != nil && *o.ResponseMimeType == "application/json"
}

// CompletionRequest is one chat completion request.
type CompletionRequest struct {
	Tier    Tier             `json:"tier"`
	Turns   []Turn           `json:"turns"`
	Tools   []ToolDefinition `json:"tools"`
	Options Options          `json:"options"`
}

// TokenUsage holds the optional provider token counts.
type TokenUsage struct {
	InputTokens   *uint64 `json:"input_tokens"`
	OutputTokens  *uint64 `json:"output_tokens"`
	ThoughtTokens *uint64 `json:"thought_tokens"`
	TotalTokens   *uint64 `json:"total_tokens"`
}

// Completion is the provider's answer.
type Completion struct {
	Content      string        `json:"content"`
	Provider     string        `json:"provider"`
	Model        string        `json:"model"`
	ToolCalls    []ToolCall    `json:"tool_calls"`
	Citations    []string      `json:"citations"`
	FinishReason *string       `json:"finish_reason"`
	Usage        *TokenUsage   `json:"usage"`
	RequestID    *string       `json:"request_id"`
	Continuation *Continuation `json:"continuation"`
}

// EmbeddingPurpose is the retrieval role of an embedded text.
type EmbeddingPurpose string

// Embedding purposes.
const (
	PurposeQuery    EmbeddingPurpose = "query"
	PurposeDocument EmbeddingPurpose = "document"
)

// DefaultEmbeddingDimensions is the pgvector column width.
const DefaultEmbeddingDimensions uint16 = 1536

// EmbeddingRequest asks for one vector.
type EmbeddingRequest struct {
	Text             string           `json:"text"`
	Purpose          EmbeddingPurpose `json:"purpose"`
	OutputDimensions uint16           `json:"output_dimensions"`
}

// QueryEmbedding builds a query embedding request of the default width.
func QueryEmbedding(text string) EmbeddingRequest {
	return EmbeddingRequest{Text: text, Purpose: PurposeQuery, OutputDimensions: DefaultEmbeddingDimensions}
}

// DocumentEmbedding builds a document embedding request of the default width.
func DocumentEmbedding(text string) EmbeddingRequest {
	return EmbeddingRequest{Text: text, Purpose: PurposeDocument, OutputDimensions: DefaultEmbeddingDimensions}
}

// Embedding is a vector and the model that produced it.
type Embedding struct {
	Model  string    `json:"model"`
	Values []float32 `json:"values"`
}

// Provider is the provider-agnostic LLM abstraction.
type Provider interface {
	Complete(ctx context.Context, request *CompletionRequest) (*Completion, error)
	Embed(ctx context.Context, request *EmbeddingRequest) (*Embedding, error)
}

// Fake is the deterministic offline provider for tests and development.
type Fake struct{}

var fakeModels = map[Tier]string{
	TierFast: "fake-fast-v1", TierBalanced: "fake-balanced-v1", TierReasoning: "fake-reasoning-v1",
}

// Complete echoes the last user message or tool result.
func (Fake) Complete(_ context.Context, request *CompletionRequest) (*Completion, error) {
	model := fakeModels[request.Tier]
	reason := "completed"

	return &Completion{
		Content: "[fake:" + model + "] " + lastInput(request.Turns), Provider: "fake", Model: model,
		ToolCalls: []ToolCall{}, Citations: []string{}, FinishReason: &reason,
	}, nil
}

func lastInput(turns []Turn) string {
	for i := len(turns) - 1; i >= 0; i-- {
		turn := turns[i]
		if turn.Kind == TurnMessage && turn.Role == RoleUser {
			return turn.Content
		}
		if turn.Kind == TurnToolResult {
			return string(turn.Result)
		}
	}

	return ""
}

// Embed returns a vector whose first two cells encode the text length.
func (Fake) Embed(_ context.Context, request *EmbeddingRequest) (*Embedding, error) {
	if request.OutputDimensions == 0 {
		return nil, New(ErrInvalidEmbedding)
	}
	values := make([]float32, request.OutputDimensions)
	values[0] = float32(len(request.Text))
	if len(values) > 1 {
		values[1] = 1
	}

	return &Embedding{Model: "fake-embedding-v1", Values: values}, nil
}

// Kind classifies a provider failure.
type Kind string

// Failure kinds, one per Rust LlmError variant.
const (
	ErrNotConfigured        Kind = "not_configured"
	ErrAuthentication       Kind = "authentication"
	ErrRateLimited          Kind = "rate_limited"
	ErrTimeout              Kind = "timeout"
	ErrModelUnavailable     Kind = "model_unavailable"
	ErrBillingRequired      Kind = "billing_required"
	ErrQuotaExhausted       Kind = "quota_exhausted"
	ErrRequestInvalid       Kind = "request_invalid"
	ErrUnsupportedContent   Kind = "unsupported_content_type"
	ErrInvalidToolCalls     Kind = "invalid_tool_calls"
	ErrInvalidResponse      Kind = "invalid_response"
	ErrTransport            Kind = "transport"
	ErrContinuationMismatch Kind = "continuation_mismatch"
	ErrInvalidEmbedding     Kind = "invalid_embedding"
	ErrCallBudgetExceeded   Kind = "call_budget_exceeded"
)

// Error is a typed provider failure; RetryAfterSecs is set for rate limits and quotas.
type Error struct {
	Kind           Kind
	RetryAfterSecs *uint64
}

// New builds an error of the given kind.
func New(kind Kind) *Error { return &Error{Kind: kind} }

// WithRetry builds a rate-limit or quota error with a retry hint.
func WithRetry(kind Kind, secs *uint64) *Error { return &Error{Kind: kind, RetryAfterSecs: secs} }

// Error never carries prompt text.
func (e *Error) Error() string {
	text := "LLM provider failure: " + string(e.Kind)
	if e.RetryAfterSecs != nil {
		text += " (retry after " + strconv.FormatUint(*e.RetryAfterSecs, 10) + " seconds)"
	}

	return text
}

// MayFallback reports whether the next configured chat model may be tried.
func (e *Error) MayFallback() bool {
	switch e.Kind {
	case ErrModelUnavailable, ErrRateLimited, ErrTimeout, ErrTransport, ErrInvalidResponse:
		return true
	}

	return false
}

// KindOf returns the failure kind of err, or "" when err is not an *Error.
func KindOf(err error) Kind {
	if typed, ok := err.(*Error); ok {
		return typed.Kind
	}

	return ""
}
