package piiredaction

import (
	"context"

	"github.com/luisfelipeluis49/actaz/services/agents"
)

// Provider wraps any agents.Provider so only redacted text leaves the process.
type Provider struct {
	inner agents.Provider
}

// Wrap puts the gate in front of inner (also the test fakes).
func Wrap(inner agents.Provider) *Provider { return &Provider{inner: inner} }

// Complete redacts the request, calls the inner provider and restores the answer.
func (p *Provider) Complete(ctx context.Context, request *agents.CompletionRequest) (*agents.Completion, error) {
	m := NewMap()
	completion, err := p.inner.Complete(ctx, redactRequest(request, m))
	if err != nil {
		return nil, err
	}
	restored := *completion
	restored.Citations = append([]string{}, completion.Citations...)
	restored.ToolCalls = append([]agents.ToolCall{}, completion.ToolCalls...)
	restoreCompletion(&restored, m, request.Options.WantsJSON())

	return &restored, nil
}

// Embed is one-way: the vector is computed from redacted text and nothing is
// restored (indexed chunks and queries alike).
func (p *Provider) Embed(ctx context.Context, request *agents.EmbeddingRequest) (*agents.Embedding, error) {
	redacted := *request
	redacted.Text = Redact(request.Text, NewMap())

	return p.inner.Embed(ctx, &redacted)
}
