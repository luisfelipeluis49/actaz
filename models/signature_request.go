package models

import (
	"slices"
	"time"
)

// PermissionManageSignatures gates creating, sending, consulting, and cancelling signature requests.
const PermissionManageSignatures = "assinaturas.gerir"

// MaxSignatureSigners is the maximum number of signers allowed on one request.
const MaxSignatureSigners = 10

// Signature request lifecycle statuses (#67, ADR 0068).
const (
	SignatureStatusPending   = "pending"
	SignatureStatusSending   = "sending"
	SignatureStatusSent      = "sent"
	SignatureStatusSigned    = "signed"
	SignatureStatusRefused   = "refused"
	SignatureStatusCancelled = "cancelled"
	SignatureStatusFailed    = "failed"
)

// SignatureStatuses lists all valid signature request statuses.
var SignatureStatuses = []string{
	SignatureStatusPending,
	SignatureStatusSending,
	SignatureStatusSent,
	SignatureStatusSigned,
	SignatureStatusRefused,
	SignatureStatusCancelled,
	SignatureStatusFailed,
}

// IsSignatureTerminal reports whether status is final and accepts no further transitions.
func IsSignatureTerminal(status string) bool {
	return slices.Contains([]string{
		SignatureStatusSigned,
		SignatureStatusRefused,
		SignatureStatusCancelled,
		SignatureStatusFailed,
	}, status)
}

// SignatureRequest represents one electronic signature request for an approved Vault PDF.
type SignatureRequest struct {
	ID                  int64      `json:"id"`
	FirmID              int64      `json:"firm_id"`
	VaultDocumentID     *int64     `json:"vault_document_id"`
	VaultVersionNumber  int32      `json:"vault_version_number"`
	PreSignSHA256       string     `json:"pre_sign_sha256"`
	Status              string     `json:"status"`
	Provider            *string    `json:"provider"`
	ProviderRef         *string    `json:"-"`
	CallbackTokenSHA256 *string    `json:"-"`
	SignedSHA256        *string    `json:"signed_sha256"`
	SignedVersionID     *int64     `json:"signed_version_id"`
	CreatedByUserID     *int64     `json:"created_by_user_id"`
	SentByUserID        *int64     `json:"sent_by_user_id"`
	CancelledByUserID   *int64     `json:"cancelled_by_user_id"`
	SentAt              *time.Time `json:"sent_at"`
	SignedAt            *time.Time `json:"signed_at"`
	CancelledAt         *time.Time `json:"cancelled_at"`
	ClosedAt            *time.Time `json:"closed_at"`
	Revision            int64      `json:"revision"`
	CreatedAt           time.Time  `json:"created_at"`
	UpdatedAt           time.Time  `json:"updated_at"`
}

// TableName returns the database table name.
func (SignatureRequest) TableName() string { return "signature_requests" }

// IsTerminal reports whether the request has reached a terminal state.
func (r SignatureRequest) IsTerminal() bool {
	return IsSignatureTerminal(r.Status)
}
