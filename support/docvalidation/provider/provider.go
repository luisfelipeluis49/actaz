// Package provider defines the data-agnostic multimodal provider contract
// for client document validation without pulling tenancy/policy dependencies.
package provider

import "context"

// ContentPart is a text, PDF document, or image block sent in an LLM user turn.
type ContentPart struct {
	Kind     string
	Text     string
	MimeType string
	Data     string
}

// Message is one chat turn sent to a document validation Provider.
type Message struct {
	Role    string
	Content string
	Parts   []ContentPart
}

// CompletionRequest is the provider-agnostic multimodal validation request.
type CompletionRequest struct {
	Tier               string
	Messages           []Message
	Temperature        float64
	MaxOutputTokens    int
	ResponseJSONSchema bool
}

// TokenUsage captures optional provider token counts.
type TokenUsage struct {
	InputTokens   *int64
	OutputTokens  *int64
	ThoughtTokens *int64
	TotalTokens   *int64
}

// Completion is the provider's response to a CompletionRequest.
type Completion struct {
	Content      string
	Provider     string
	Model        string
	FinishReason *string
	Usage        *TokenUsage
	RequestID    *string
}

// Provider completes a multimodal document validation prompt.
type Provider interface {
	Complete(ctx context.Context, req CompletionRequest) (Completion, error)
}
