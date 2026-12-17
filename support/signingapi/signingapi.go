// Package signingapi defines the hosted electronic-signature provider interface and ZapSign adapter (#67, ADR 0068).
package signingapi

import (
	"context"

	"github.com/luisfelipeluis49/actaz/config"
)

// OutboundSigner is one signer as sent to the provider.
type OutboundSigner struct {
	Name  string
	Email string
}

// OutboundDocument holds the exact PDF bytes and metadata sent to the provider.
type OutboundDocument struct {
	PDF         []byte
	ExternalRef string
	Signers     []OutboundSigner
	CallbackURL string
}

// ProviderStatus enumerates the provider's state for a sent document.
type ProviderStatus int

const (
	ProviderPending ProviderStatus = iota
	ProviderRefused
	ProviderSigned
)

// ProviderState represents the provider's response for one document.
type ProviderState struct {
	Status    ProviderStatus
	SignedPDF []byte
}

// Signer abstracts the hosted signing provider.
type Signer interface {
	Provider() string
	Send(ctx context.Context, doc OutboundDocument) (string, error)
	Fetch(ctx context.Context, providerRef string) (ProviderState, error)
}

// NewConfiguredSigner builds a ZapSignSigner from config when configured, or returns nil.
func NewConfiguredSigner(cfg config.Signatures) Signer {
	if !cfg.IsConfigured() {
		return nil
	}

	return NewZapSignSigner(cfg.ZapSignBaseURL, cfg.ZapSignAPIToken)
}
