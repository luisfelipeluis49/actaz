package pages

import (
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// VaultCaseOption is a visible case in the Vault link dropdown.
type VaultCaseOption struct {
	ID    int64  `json:"id"`
	Label string `json:"label"`
}

// VaultContactOption is a contact in the Vault link dropdown.
type VaultContactOption struct {
	ID   int64  `json:"id"`
	Name string `json:"name"`
}

// VaultVersionRow is one non-erased version of a Vault document.
type VaultVersionRow struct {
	ID                    int64     `json:"id"`
	VersionNumber         int32     `json:"version_number"`
	MimeType              string    `json:"mime_type"`
	SizeBytes             int64     `json:"size_bytes"`
	Sha256                string    `json:"sha256"`
	UploadedBy            *string   `json:"uploaded_by"`
	ChangeNote            *string   `json:"change_note"`
	RestoredFromVersionID *int64    `json:"restored_from_version_id"`
	CreatedAt             time.Time `json:"created_at"`
}

// VaultLifecycleLogRow is one GED lifecycle transition entry.
type VaultLifecycleLogRow struct {
	ID                    int64     `json:"id"`
	FromState             *string   `json:"from_state"`
	ToState               string    `json:"to_state"`
	Actor                 *string   `json:"actor"`
	Reason                *string   `json:"reason"`
	OutsidePlatformSigned bool      `json:"outside_platform_signed"`
	CreatedAt             time.Time `json:"created_at"`
}

// VaultDocumentRow is one visible document in Erp/Law/Vault.
type VaultDocumentRow struct {
	ID                       int64                  `json:"id"`
	Title                    string                 `json:"title"`
	Kind                     *string                `json:"kind"`
	ConfidentialityLevel     string                 `json:"confidentiality_level"`
	LifecycleState           string                 `json:"lifecycle_state"`
	RequiresReview           bool                   `json:"requires_review"`
	CurrentVersionNumber     int32                  `json:"current_version_number"`
	Revision                 int64                  `json:"revision"`
	AllowedTransitions       []string               `json:"allowed_transitions"`
	DocumentOrigin           string                 `json:"document_origin"`
	DigitizedAt              *date.Date             `json:"digitized_at"`
	DigitizedByName          *string                `json:"digitized_by_name"`
	DigitizationDocumentType *string                `json:"digitization_document_type"`
	DigitizationProcess      *string                `json:"digitization_process"`
	LastIntegrityCheckAt     *time.Time             `json:"last_integrity_check_at"`
	LastIntegrityStatus      *string                `json:"last_integrity_status"`
	RetentionEndsOn          *date.Date             `json:"retention_ends_on"`
	LegalHold                bool                   `json:"legal_hold"`
	LegalHoldReason          *string                `json:"legal_hold_reason"`
	CaseID                   *int64                 `json:"case_id"`
	CaseLabel                *string                `json:"case_label"`
	ContactID                *int64                 `json:"contact_id"`
	ContactName              *string                `json:"contact_name"`
	UploadedBy               *string                `json:"uploaded_by"`
	SizeBytes                *int64                 `json:"size_bytes"`
	MimeType                 *string                `json:"mime_type"`
	Sha256                   *string                `json:"sha256"`
	CreatedAt                *time.Time             `json:"created_at"`
	CanDelete                bool                   `json:"can_delete"`
	Versions                 []VaultVersionRow      `json:"versions"`
	LifecycleLogs            []VaultLifecycleLogRow `json:"lifecycle_logs"`
}

// Vault is the Inertia props of `Erp/Law/Vault`.
type Vault struct {
	Firm                   models.Firm          `json:"firm"`
	Documents              []VaultDocumentRow   `json:"documents"`
	Cases                  []VaultCaseOption    `json:"cases"`
	Contacts               []VaultContactOption `json:"contacts"`
	Kinds                  []string             `json:"kinds"`
	LifecycleStates        []string             `json:"lifecycle_states"`
	SelectedLifecycleState *string              `json:"selected_lifecycle_state"`
	CanManage              bool                 `json:"can_manage"`
	CanManageLifecycle     bool                 `json:"can_manage_lifecycle"`
	CanDispose             bool                 `json:"can_dispose"`
}

// Component is the page path under resources/js/pages.
func (Vault) Component() string { return "Erp/Law/Vault" }
