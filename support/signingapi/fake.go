package signingapi

import (
	"context"
	"fmt"
	"net/http"
	"sync"

	"go.laravel.com/web"
)

// SentRecord records one outbound call made to FakeSigner.
type SentRecord struct {
	PDF         []byte
	ExternalRef string
	SignerCount int
	CallbackURL string
	ProviderRef string
}

// FakeSigner is an in-memory Signer for tests; no network calls ever happen.
type FakeSigner struct {
	mu    sync.Mutex
	sent  []SentRecord
	state ProviderState
}

// NewFakeSigner returns a FakeSigner starting in ProviderPending state.
func NewFakeSigner() *FakeSigner {
	return &FakeSigner{state: ProviderState{Status: ProviderPending}}
}

// Provider returns "fake".
func (*FakeSigner) Provider() string { return "fake" }

// Send records the outbound document and returns a deterministic provider reference.
func (f *FakeSigner) Send(_ context.Context, doc OutboundDocument) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	ref := fmt.Sprintf("fake-ref-%d", len(f.sent)+1)
	pdfCopy := append([]byte(nil), doc.PDF...)
	f.sent = append(f.sent, SentRecord{
		PDF:         pdfCopy,
		ExternalRef: doc.ExternalRef,
		SignerCount: len(doc.Signers),
		CallbackURL: doc.CallbackURL,
		ProviderRef: ref,
	})

	return ref, nil
}

// Fetch returns the configured ProviderState.
func (f *FakeSigner) Fetch(_ context.Context, _ string) (ProviderState, error) {
	f.mu.Lock()
	defer f.mu.Unlock()

	return f.state, nil
}

// Sent returns a copy of all recorded Send calls.
func (f *FakeSigner) Sent() []SentRecord {
	f.mu.Lock()
	defer f.mu.Unlock()
	out := make([]SentRecord, len(f.sent))
	copy(out, f.sent)

	return out
}

// SetState sets the ProviderState returned by subsequent Fetch calls.
func (f *FakeSigner) SetState(state ProviderState) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.state = state
}

// NoNetworkSigner fails immediately if any provider call is attempted.
type NoNetworkSigner struct{}

// Provider returns "none".
func (NoNetworkSigner) Provider() string { return "none" }

// Send always returns a 502 error.
func (NoNetworkSigner) Send(context.Context, OutboundDocument) (string, error) {
	return "", &web.Error{Status: http.StatusBadGateway, Message: "Assinatura desativada nos testes."}
}

// Fetch always returns a 502 error.
func (NoNetworkSigner) Fetch(context.Context, string) (ProviderState, error) {
	return ProviderState{}, &web.Error{Status: http.StatusBadGateway, Message: "Assinatura desativada nos testes."}
}
