// Package docvalidation validates required case documents deterministically
// and via an optional multimodal LLM provider (#60, ADR 0054).
package docvalidation

import (
	"context"
	"sync"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/docvalidation/provider"
)

// SealedPlaceholder is returned by agent tools for sealed cases instead of any case or document data.
const SealedPlaceholder = "Processo restrito"

// Provider types re-exported from the leaf provider package.
type (
	ContentPart       = provider.ContentPart
	Message           = provider.Message
	CompletionRequest = provider.CompletionRequest
	TokenUsage        = provider.TokenUsage
	Completion        = provider.Completion
	Provider          = provider.Provider
)

// DispatchFunc queues asynchronous document validation for a requirement.
type DispatchFunc func(ctx context.Context, firmID int64, userID *int64, reqID, docID int64) error

var (
	dispatchMu sync.RWMutex
	dispatcher DispatchFunc
)

// RegisterDispatcher installs the queue dispatcher at application startup.
func RegisterDispatcher(fn DispatchFunc) {
	dispatchMu.Lock()
	defer dispatchMu.Unlock()
	dispatcher = fn
}

func currentDispatcher() DispatchFunc {
	dispatchMu.RLock()
	defer dispatchMu.RUnlock()

	return dispatcher
}

// EffectiveErpAIEnabled reports whether Gemini is configured and the firm confirmed ERP AI + ANPD transfer.
func EffectiveErpAIEnabled(geminiConfigured bool, firm *models.Firm) bool {
	if !geminiConfigured || firm == nil {
		return false
	}

	return firm.SiteIdentity().ErpAIIsEnabled()
}
