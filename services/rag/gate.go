package rag

import (
	"context"
	"errors"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Search limits.
const (
	DefaultSearchLimit = 10
	MaxSearchLimit     = 50
)

// Errors a caller maps to a status: the provider failed, or returned a vector
// of the wrong width.
var (
	ErrProvider      = errors.New("rag: the embedding provider failed")
	ErrBadEmbedding  = errors.New("rag: the embedding has the wrong width")
	ErrNoProvider    = errors.New("rag: no provider")
	ErrTranscription = errors.New("rag: the transcription provider failed")
)

// Deps is what indexing and search need: the (redacting) provider, the
// embedding model and width, and whether Gemini is configured at all.
type Deps struct {
	Provider         agents.Provider
	Model            string
	Dimensions       uint16
	GeminiConfigured bool
}

// AIEnabled is the shared "IA no ERP" gate: Gemini is configured and the firm
// confirmed the opt-in with the ANPD transfer evidence.
func AIEnabled(ctx context.Context, geminiConfigured bool, firmID int64) bool {
	if !geminiConfigured {
		return false
	}
	firm, err := model.Find[models.Firm](ctx, firmID)
	if err != nil {
		return false
	}

	return firm.SiteIdentity().ErpAIIsEnabled()
}

// memberContext puts the user's active membership on ctx (nil when none).
func memberContext(ctx context.Context, userID, firmID int64) (context.Context, bool, error) {
	if m := tenancy.From(ctx); m != nil && m.Membership.UserID == userID && m.Firm.ID == firmID {
		return ctx, true, nil
	}
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil || member == nil {
		return ctx, false, err
	}

	return tenancy.With(ctx, member), true, nil
}
