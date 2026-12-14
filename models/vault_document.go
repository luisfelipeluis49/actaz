package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
)

// Vault document lifecycle states, origins and kinds.
const (
	StateSolicitado   = "solicitado"
	StateRascunho     = "rascunho"
	StateEmRevisao    = "em_revisao"
	StateAprovado     = "aprovado"
	StateEmAssinatura = "em_assinatura"
	StateAssinado     = "assinado"
	StateArquivado    = "arquivado"
	StateRetencao     = "retencao"
	StateDescartado   = "descartado"

	OriginNatoDigital  = "nato_digital"
	OriginDigitalizado = "digitalizado"

	SurfaceVault = "vault_document"
)

// DocumentKinds are the allowed categories for a Vault document.
var DocumentKinds = []string{
	"contract",
	"petition",
	"power_of_attorney",
	"evidence",
	"receipt",
	"other",
}

// LifecycleStates are the ordered GED lifecycle states.
var LifecycleStates = []string{
	StateSolicitado,
	StateRascunho,
	StateEmRevisao,
	StateAprovado,
	StateEmAssinatura,
	StateAssinado,
	StateArquivado,
	StateRetencao,
	StateDescartado,
}

// VaultDocument is a firm-scoped encrypted document in the Vault (Cofre).
type VaultDocument struct {
	ID                           int64                    `json:"id"`
	FirmID                       int64                    `json:"firm_id"`
	TitleEncrypted               string                   `json:"-"`
	Kind                         string                   `json:"kind"`
	LegalCaseID                  *int64                   `json:"legal_case_id"`
	ContactID                    *int64                   `json:"contact_id"`
	UploadedByID                 *int64                   `json:"uploaded_by_id"`
	RetentionObligation          bool                     `json:"retention_obligation" db:",default"`
	ConfidentialityLevel         string                   `json:"confidentiality_level" db:",default"`
	ErasedAt                     *time.Time               `json:"erased_at"`
	Disk                         string                   `json:"-"`
	StoragePath                  string                   `json:"-"`
	DataKeyEncrypted             string                   `json:"-"`
	MimeType                     string                   `json:"mime_type"`
	SizeBytes                    int64                    `json:"size_bytes"`
	Sha256                       string                   `json:"sha256"`
	SourceFilingProofID          *int64                   `json:"source_filing_proof_id"`
	TranscriptEncrypted          *crypt.Encrypted[string] `json:"-"`
	TranscriptModel              *string                  `json:"transcript_model"`
	TranscribedAt                *time.Time               `json:"transcribed_at"`
	ExternalConnector            *string                  `json:"external_connector"`
	ExternalDriveID              *string                  `json:"external_drive_id"`
	ExternalItemID               *string                  `json:"external_item_id"`
	ExternalEtag                 *string                  `json:"external_etag"`
	LifecycleState               string                   `json:"lifecycle_state" db:",default"`
	RequiresReview               bool                     `json:"requires_review" db:",default"`
	DraftAuthorID                *int64                   `json:"draft_author_id"`
	CurrentVersionNumber         int32                    `json:"current_version_number" db:",default"`
	Revision                     int64                    `json:"revision" db:",default"`
	DocumentOrigin               string                   `json:"document_origin" db:",default"`
	DigitizedAt                  *date.Date               `json:"digitized_at"`
	DigitizedByNameEncrypted     *crypt.Encrypted[string] `json:"-"`
	DigitizationDocumentType     *string                  `json:"digitization_document_type"`
	DigitizationProcessEncrypted *crypt.Encrypted[string] `json:"-"`
	LastIntegrityCheckAt         *time.Time               `json:"last_integrity_check_at"`
	LastIntegrityStatus          *string                  `json:"last_integrity_status"`
	ArchivedAt                   *time.Time               `json:"archived_at"`
	RetentionEndsOn              *date.Date               `json:"retention_ends_on"`
	LegalHold                    bool                     `json:"legal_hold" db:",default"`
	LegalHoldReasonEncrypted     *crypt.Encrypted[string] `json:"-"`
	LegalHoldByID                *int64                   `json:"legal_hold_by_id"`
	LegalHoldAt                  *time.Time               `json:"legal_hold_at"`
	DeletedAt                    *time.Time               `json:"deleted_at"`
	CreatedAt                    time.Time                `json:"created_at"`
	UpdatedAt                    time.Time                `json:"updated_at"`
}

// TableName is `vault_documents`.
func (VaultDocument) TableName() string { return "vault_documents" }

// CanDelete reports whether retention rules allow soft-deleting the document.
func (d VaultDocument) CanDelete() bool {
	return !d.RetentionObligation && d.SourceFilingProofID == nil && d.Kind != "receipt"
}

// VaultDocumentVersion is a stored encrypted version of a VaultDocument.
type VaultDocumentVersion struct {
	ID                    int64                    `json:"id"`
	FirmID                int64                    `json:"firm_id"`
	DocumentID            int64                    `json:"document_id"`
	VersionNumber         int32                    `json:"version_number"`
	Disk                  string                   `json:"-"`
	StoragePath           string                   `json:"-"`
	DataKeyEncrypted      string                   `json:"-"`
	MimeType              string                   `json:"mime_type"`
	SizeBytes             int64                    `json:"size_bytes"`
	Sha256                string                   `json:"sha256"`
	UploadedByID          *int64                   `json:"uploaded_by_id"`
	ChangeNoteEncrypted   *crypt.Encrypted[string] `json:"-"`
	RestoredFromVersionID *int64                   `json:"restored_from_version_id"`
	ErasedAt              *time.Time               `json:"erased_at"`
	CreatedAt             time.Time                `json:"created_at"`
}

// TableName is `vault_document_versions`.
func (VaultDocumentVersion) TableName() string { return "vault_document_versions" }

// VaultDocumentLifecycleLog is an append-only GED lifecycle transition entry.
type VaultDocumentLifecycleLog struct {
	ID                    int64                    `json:"id"`
	FirmID                int64                    `json:"firm_id"`
	DocumentID            int64                    `json:"document_id"`
	UserID                *int64                   `json:"user_id"`
	UserPseudonym         *string                  `json:"user_pseudonym"`
	FromState             *string                  `json:"from_state"`
	ToState               string                   `json:"to_state"`
	ReasonEncrypted       *crypt.Encrypted[string] `json:"-"`
	OutsidePlatformSigned bool                     `json:"outside_platform_signed" db:",default"`
	CreatedAt             time.Time                `json:"created_at"`
}

// TableName is `vault_document_lifecycle_logs`.
func (VaultDocumentLifecycleLog) TableName() string { return "vault_document_lifecycle_logs" }

// VaultAccessLog is an append-only access audit entry for a VaultDocument.
type VaultAccessLog struct {
	ID         int64     `json:"id"`
	FirmID     int64     `json:"firm_id"`
	DocumentID int64     `json:"document_id"`
	UserID     int64     `json:"user_id"`
	Action     string    `json:"action"`
	CreatedAt  time.Time `json:"created_at"`
}

// TableName is `vault_access_logs`.
func (VaultAccessLog) TableName() string { return "vault_access_logs" }
