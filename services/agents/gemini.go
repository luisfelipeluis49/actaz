package agents

import (
	"context"
	"encoding/json"
	"errors"
	"strings"
	"time"
)

// Gemini endpoints and limits. This file is the only place the Gemini host is named.
const (
	InteractionsURL = "https://generativelanguage.googleapis.com/v1beta/interactions"
	EmbeddingURL    = "https://generativelanguage.googleapis.com/v1beta/models"
	// MaxInlineDataBytes is the Interactions API inline base64 payload budget (20 MiB, ADR 0052).
	MaxInlineDataBytes = 20 * 1024 * 1024
	// ProviderCallBudget is the wall-clock budget shared by every chat-model fallback attempt.
	ProviderCallBudget = 25 * time.Second
)

// Secret holds the API key. It prints as "Sensitive" so a logged request never shows it.
type Secret struct{ value string }

// String hides the value.
func (Secret) String() string { return "Sensitive" }

// GoString hides the value.
func (Secret) GoString() string { return "Sensitive" }

// Reveal returns the key for the transport that signs the request.
func (s Secret) Reveal() string { return s.value }

// HTTPRequest is a redacted request sent to the provider.
type HTTPRequest struct {
	URL     string
	APIKey  Secret
	Body    json.RawMessage
	Timeout time.Duration
}

// HTTPResponse is what the transport got back.
type HTTPResponse struct {
	Status  int
	Headers map[string]string
	Body    []byte
}

// Transport failures.
var (
	ErrTransportTimeout = errors.New("gemini transport timed out")
	ErrTransportNetwork = errors.New("gemini transport failed")
)

// Transport is the narrow seam that keeps provider tests offline.
type Transport interface {
	Send(ctx context.Context, request HTTPRequest) (*HTTPResponse, error)
}

// GeminiProvider talks to the Gemini Interactions API. Only the redacting
// factory builds one (services/piiredaction, ADR 0075).
type GeminiProvider struct {
	apiKey         string
	tierModels     [3]string
	fallbackModels []string
	embeddingModel string
	transport      Transport
	budget         time.Duration
}

// NewGeminiProvider builds the provider; a transport is always supplied explicitly.
func NewGeminiProvider(apiKey string, tierModels [3]string, fallbacks []string, embeddingModel string, transport Transport) *GeminiProvider {
	return &GeminiProvider{
		apiKey: apiKey, tierModels: tierModels, fallbackModels: fallbacks,
		embeddingModel: embeddingModel, transport: transport, budget: ProviderCallBudget,
	}
}

func (p *GeminiProvider) configured() bool { return strings.TrimSpace(p.apiKey) != "" }

func (p *GeminiProvider) modelFor(tier Tier) string {
	return map[Tier]string{TierFast: p.tierModels[0], TierBalanced: p.tierModels[1], TierReasoning: p.tierModels[2]}[tier]
}

// candidates is the tier model followed by the distinct fallbacks.
func (p *GeminiProvider) candidates(tier Tier) []string {
	models := []string{strings.TrimSpace(p.modelFor(tier))}
	for _, model := range p.fallbackModels {
		model = strings.TrimSpace(model)
		if model != "" && !contains(models, model) {
			models = append(models, model)
		}
	}

	return models
}

func contains(list []string, item string) bool {
	for _, entry := range list {
		if entry == item {
			return true
		}
	}

	return false
}

// send maps transport failures to typed errors inside the call budget.
func (p *GeminiProvider) send(ctx context.Context, request HTTPRequest) (*HTTPResponse, error) {
	if ctx.Err() != nil {
		return nil, New(ErrCallBudgetExceeded)
	}
	response, err := p.transport.Send(ctx, request)
	switch {
	case err == nil:
		return response, nil
	case errors.Is(err, ErrTransportTimeout), errors.Is(err, context.DeadlineExceeded):
		return nil, New(ErrTimeout)
	default:
		return nil, New(ErrTransport)
	}
}

func (p *GeminiProvider) request(url string, body any, timeout time.Duration) (HTTPRequest, error) {
	encoded, err := json.Marshal(body)
	if err != nil {
		return HTTPRequest{}, New(ErrRequestInvalid)
	}

	return HTTPRequest{URL: url, APIKey: Secret{p.apiKey}, Body: encoded, Timeout: timeout}, nil
}

// Complete runs the chat model candidates until one answers.
func (p *GeminiProvider) Complete(ctx context.Context, request *CompletionRequest) (*Completion, error) {
	if !p.configured() {
		return nil, New(ErrNotConfigured)
	}
	pinned, err := continuationModel(request.Turns)
	if err != nil {
		return nil, err
	}
	models := p.candidates(request.Tier)
	if pinned != "" {
		models = []string{pinned}
	}
	ctx, cancel := context.WithTimeout(ctx, p.budget)
	defer cancel()

	return p.tryModels(ctx, models, request)
}

func (p *GeminiProvider) tryModels(ctx context.Context, models []string, request *CompletionRequest) (*Completion, error) {
	var last error = New(ErrCallBudgetExceeded)
	for _, model := range models {
		completion, err := p.interaction(ctx, model, request)
		if err == nil {
			return checked(completion, request.Tools)
		}
		var typed *Error
		if !errors.As(err, &typed) || !typed.MayFallback() || ctx.Err() != nil {
			return nil, err
		}
		last = err
	}

	return nil, last
}

func checked(completion *Completion, tools []ToolDefinition) (*Completion, error) {
	if err := validateToolCalls(completion.ToolCalls, tools); err != nil {
		return nil, err
	}

	return completion, nil
}

func (p *GeminiProvider) interaction(ctx context.Context, model string, request *CompletionRequest) (*Completion, error) {
	body, err := interactionBody(model, request)
	if err != nil {
		return nil, err
	}
	deadline, _ := ctx.Deadline()
	httpRequest, err := p.request(InteractionsURL, body, time.Until(deadline))
	if err != nil {
		return nil, err
	}
	response, err := p.send(ctx, httpRequest)
	if err != nil {
		return nil, err
	}
	if response.Status < 200 || response.Status >= 300 {
		return nil, classifyError(response)
	}

	return parseCompletion(response.Body, response.Headers["x-request-id"], model)
}
