// Package siteassistant is the website assistant (ADR 0010): it answers
// visitor questions from the public site's content. It gives institutional
// information only, never legal advice.
//
// The provider call goes through the Gemini transport of the AGENTS wave;
// until it registers a Provider, the site reports the assistant as not
// configured.
package siteassistant

import (
	"context"
	"sync"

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

// Completion is a model reply with the metadata the audit log keeps.
type Completion struct {
	Content      string
	Provider     string
	Model        string
	FinishReason string
	Usage        map[string]any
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

var (
	mutex    sync.RWMutex
	provider Provider
)

// Register installs the provider; nil removes it.
func Register(next Provider) {
	mutex.Lock()
	defer mutex.Unlock()

	provider = next
}

// Current is the registered provider, or nil.
func Current() Provider {
	mutex.RLock()
	defer mutex.RUnlock()

	return provider
}
