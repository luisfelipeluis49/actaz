package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// VaultRetentionPolicy overrides the firm's retention years per document kind.
type VaultRetentionPolicy struct {
	ID              int64     `json:"id"`
	FirmID          int64     `json:"firm_id"`
	DocumentKind    string    `json:"document_kind"`
	RetentionYears  int32     `json:"retention_years"`
	LegalFloorYears int32     `json:"legal_floor_years"`
	UpdatedByID     *int64    `json:"updated_by_id"`
	CreatedAt       time.Time `json:"created_at"`
	UpdatedAt       time.Time `json:"updated_at"`
}

// TableName is `vault_retention_policies`.
func (VaultRetentionPolicy) TableName() string { return "vault_retention_policies" }

// VaultDisposalRequest is a two-person approval request to dispose eligible Vault documents.
type VaultDisposalRequest struct {
	ID                    int64                    `json:"id"`
	FirmID                int64                    `json:"firm_id"`
	RequestedByID         *int64                   `json:"requested_by_id"`
	RequestedByPseudonym  *string                  `json:"requested_by_pseudonym"`
	ReasonEncrypted       crypt.Encrypted[string]  `json:"-"`
	Status                string                   `json:"status" db:",default"`
	DecidedByID           *int64                   `json:"decided_by_id"`
	DecidedByPseudonym    *string                  `json:"decided_by_pseudonym"`
	DecidedAt             *time.Time               `json:"decided_at"`
	DecisionNoteEncrypted *crypt.Encrypted[string] `json:"-"`
	Revision              int64                    `json:"revision" db:",default"`
	CreatedAt             time.Time                `json:"created_at"`
	UpdatedAt             time.Time                `json:"updated_at"`
}

// TableName is `vault_disposal_requests`.
func (VaultDisposalRequest) TableName() string { return "vault_disposal_requests" }

// VaultDisposalRequestItem links a Vault document to a disposal request.
type VaultDisposalRequestItem struct {
	ID                int64  `json:"id"`
	FirmID            int64  `json:"firm_id"`
	DisposalRequestID int64  `json:"disposal_request_id"`
	DocumentID        int64  `json:"document_id"`
	Sha256            string `json:"sha256"`
}

// TableName is `vault_disposal_request_items`.
func (VaultDisposalRequestItem) TableName() string { return "vault_disposal_request_items" }

// DisposalTermItem is one document snapshot inside an append-only disposal term.
type DisposalTermItem struct {
	DocumentID int64  `json:"document_id"`
	Sha256     string `json:"sha256"`
	Kind       string `json:"kind"`
}

// VaultDisposalTerm is the immutable audit record of an executed disposal.
type VaultDisposalTerm struct {
	ID                   int64                       `json:"id"`
	FirmID               int64                       `json:"firm_id"`
	DisposalRequestID    int64                       `json:"disposal_request_id"`
	RequestedByID        *int64                      `json:"requested_by_id"`
	RequestedByPseudonym *string                     `json:"requested_by_pseudonym"`
	ApprovedByID         *int64                      `json:"approved_by_id"`
	ApprovedByPseudonym  *string                     `json:"approved_by_pseudonym"`
	ReasonEncrypted      crypt.Encrypted[string]     `json:"-"`
	ItemsJSON            db.JSON[[]DisposalTermItem] `json:"items_json"`
	DisposedAt           time.Time                   `json:"disposed_at" db:",default"`
}

// TableName is `vault_disposal_terms`.
func (VaultDisposalTerm) TableName() string { return "vault_disposal_terms" }
