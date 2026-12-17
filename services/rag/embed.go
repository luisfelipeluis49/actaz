package rag

import (
	"context"
	"unicode/utf8"

	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/services/agents"
)

// estimateTokens is the usage estimate stored for an embedding call.
func estimateTokens(text string) uint64 {
	return max((uint64(utf8.RuneCountInString(text))+3)/4, 1)
}

// embedLiteral embeds one text, records its usage and returns the unit vector
// as a pgvector literal. The embedding is the only thing that leaves the app.
func embedLiteral(ctx context.Context, deps Deps, firmID int64, text string, purpose agents.EmbeddingPurpose) (string, error) {
	if deps.Provider == nil {
		return "", ErrNoProvider
	}
	embedding, err := deps.Provider.Embed(ctx, &agents.EmbeddingRequest{Text: text, Purpose: purpose, OutputDimensions: deps.Dimensions})
	if err != nil {
		return "", ErrProvider
	}
	usedModel := embedding.Model
	_ = agentrouting.RecordUsageEvent(ctx, firmID, agentrouting.Outro, agents.TierFast, &usedModel, estimateTokens(text))
	if len(embedding.Values) != int(deps.Dimensions) {
		return "", ErrBadEmbedding
	}
	normalized, err := NormalizeL2(embedding.Values)
	if err != nil {
		return "", ErrBadEmbedding
	}

	return FormatPgvector(normalized), nil
}
