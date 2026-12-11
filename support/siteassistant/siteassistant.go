// Package siteassistant is the website assistant (ADR 0010): it answers
// visitor questions from the public site's content. It gives institutional
// information only, never legal advice.
//
// The provider call goes through the Gemini transport of the AGENTS wave. The
// application holds it on the services container
// (services.Services.SiteAssistant); while that is nil the site reports the
// assistant as not configured.
package siteassistant

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
)

// MaxHistory is the number of earlier turns sent with each question.
const MaxHistory = 10

// Messages (pt-BR) of the two refusals.
const (
	MsgNotConfigured = "O assistente não está configurado. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\"."
	MsgUnavailable   = "O assistente não está disponível agora. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\"."
)

// Turn is one earlier turn of the conversation, as the browser sent it.
type Turn struct {
	FromVisitor bool
	Content     string
}

// Usage is the token accounting a provider reports; zero fields are omitted
// from the audit entry.
type Usage struct {
	PromptTokens     int `json:"prompt_tokens,omitempty"`
	CompletionTokens int `json:"completion_tokens,omitempty"`
	TotalTokens      int `json:"total_tokens,omitempty"`
}

// Completion is a model reply with the metadata the audit log keeps.
type Completion struct {
	Content      string
	Provider     string
	Model        string
	FinishReason string
	Usage        Usage
	RequestID    string
}

// Provider asks the fast-tier model for a reply. It tries the next configured
// model when one is unavailable.
type Provider interface {
	Complete(ctx context.Context, system string, history []Turn, question string) (Completion, error)
}

// EnabledFor is the one gate shared by the privacy disclosure and the chat
// endpoint: the provider is configured and the firm's published identity
// carries the whole opt-in evidence.
func EnabledFor(providerConfigured bool, firm *models.Firm) bool {
	if !providerConfigured || firm == nil {
		return false
	}

	identity, published := firm.PublishedSiteIdentity()

	return published && identity.WebsiteAssistantIsEnabled()
}
