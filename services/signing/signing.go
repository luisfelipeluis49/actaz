// Package signing implements electronic signatures through a hosted provider (#67, ADR 0068).
package signing

import (
	"crypto/sha256"
	"encoding/hex"
	"net/http"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/signingapi"
)

// Domain constants for electronic signature requests.
const (
	SubjectType         = "SignatureRequest"
	SignedReason        = "Assinatura eletrônica concluída pelo provedor (#67)"
	ScrubbedPlaceholder = "[removido]"
	PDFMime             = "application/pdf"
	StaleSendingMinutes = 15
)

// Re-export provider types from support/signingapi.
type (
	OutboundSigner   = signingapi.OutboundSigner
	OutboundDocument = signingapi.OutboundDocument
	ProviderStatus   = signingapi.ProviderStatus
	ProviderState    = signingapi.ProviderState
	Signer           = signingapi.Signer
	FakeSigner       = signingapi.FakeSigner
	SentRecord       = signingapi.SentRecord
	NoNetworkSigner  = signingapi.NoNetworkSigner
)

// Provider status constants.
const (
	ProviderPending = signingapi.ProviderPending
	ProviderRefused = signingapi.ProviderRefused
	ProviderSigned  = signingapi.ProviderSigned
)

// NewFakeSigner constructs a FakeSigner for tests.
func NewFakeSigner() *FakeSigner { return signingapi.NewFakeSigner() }

// NewSigner describes a signer when creating a signature request.
type NewSigner struct {
	Name      string
	Email     string
	ContactID *int64
}

// SignerView is a decrypted signer row for the Assinaturas page.
type SignerView struct {
	Position int32   `json:"position"`
	Name     string  `json:"name"`
	Email    string  `json:"email"`
	Status   string  `json:"status"`
	SignedAt *string `json:"signed_at"`
}

// EventView is an append-only audit trail entry for a signature request.
type EventView struct {
	Action     string  `json:"action"`
	FromStatus *string `json:"from_status"`
	ToStatus   *string `json:"to_status"`
	Actor      *string `json:"actor"`
	CreatedAt  string  `json:"created_at"`
}

// RequestView is the read model for the Assinaturas page.
type RequestView struct {
	Request       models.SignatureRequest
	DocumentTitle *string
	Signers       []SignerView
}

// DocumentOption is an eligible Vault PDF selectable on the Assinaturas page.
type DocumentOption struct {
	ID    int64  `json:"id"`
	Title string `json:"title"`
}

// ExportedSignature is one signature record included in a contact's LGPD export.
type ExportedSignature struct {
	RequestStatus string  `json:"request_status"`
	SignerStatus  string  `json:"signer_status"`
	SignedAt      *string `json:"signed_at"`
}

// SHA256Hex returns the lowercase hex-encoded SHA-256 digest of data.
func SHA256Hex(data []byte) string {
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:])
}

func conflictErr(msg string) error {
	return &web.Error{Status: http.StatusConflict, Message: msg}
}

func invalidField(field, msg string) error {
	return httperr.Field(field, msg)
}
