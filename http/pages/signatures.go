package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/signing"
)

// SignatureFilters holds the query parameters for Erp/Law/Assinaturas/Index.
type SignatureFilters struct {
	Request *int64 `json:"request"`
}

// SignatureRequestRow is one signature request row rendered on Erp/Law/Assinaturas/Index.
type SignatureRequestRow struct {
	ID                 int64                `json:"id"`
	Status             string               `json:"status"`
	Revision           int64                `json:"revision"`
	Provider           *string              `json:"provider"`
	DocumentTitle      *string              `json:"document_title"`
	DocumentSHA256     string               `json:"document_sha256"`
	VaultVersionNumber int32                `json:"vault_version_number"`
	SentAt             *string              `json:"sent_at"`
	SignedAt           *string              `json:"signed_at"`
	SignedSHA256       *string              `json:"signed_sha256"`
	CreatedAt          string               `json:"created_at"`
	Signers            []signing.SignerView `json:"signers"`
	CanSend            bool                 `json:"can_send"`
	CanConsult         bool                 `json:"can_consult"`
	CanCancel          bool                 `json:"can_cancel"`
}

// AssinaturasIndex is the Inertia page for `Erp/Law/Assinaturas/Index`.
type AssinaturasIndex struct {
	Firm           models.Firm              `json:"firm"`
	Rows           []SignatureRequestRow    `json:"rows"`
	Selected       *int64                   `json:"selected"`
	Events         []signing.EventView      `json:"events"`
	Documents      []signing.DocumentOption `json:"documents"`
	Filters        SignatureFilters         `json:"filters"`
	CanManage      bool                     `json:"can_manage"`
	SigningEnabled bool                     `json:"signing_enabled"`
}

// Component returns the Inertia page component name.
func (AssinaturasIndex) Component() string { return "Erp/Law/Assinaturas/Index" }
