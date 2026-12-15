package models

import (
	"time"

	"go.laravel.com/crypt"
)

// Permissions and publication states for document templates (#66, ADR 0066).
const (
	PermissionManageTemplates = "modelos.gerir"
	PermissionUseTemplates    = "modelos.usar"

	PublicationPublished   = "publicado"
	PublicationUnpublished = "despublicado"
)

// ClauseCategories lists the allowed categories for `document_clauses.category`.
var ClauseCategories = []string{
	"honorarios",
	"confidencialidade",
	"foro",
	"rescisao",
	"lgpd",
	"procuracao",
	"outros",
}

// DocumentClause is a reusable clause header whose edits create immutable versions.
type DocumentClause struct {
	ID               int64     `json:"id"`
	FirmID           int64     `json:"firm_id"`
	Category         string    `json:"category"`
	Title            string    `json:"title"`
	Tags             string    `json:"tags" db:",default"`
	AppliesTo        *string   `json:"applies_to"`
	Active           bool      `json:"active" db:",default"`
	CurrentVersionID *int64    `json:"current_version_id"`
	Revision         int64     `json:"revision" db:",default"`
	CreatedByID      int64     `json:"created_by_id"`
	CreatedAt        time.Time `json:"created_at"`
	UpdatedAt        time.Time `json:"updated_at"`
}

// TableName is `document_clauses`.
func (DocumentClause) TableName() string { return "document_clauses" }

// DocumentClauseVersion is an immutable snapshot of a clause's content.
type DocumentClauseVersion struct {
	ID            int64     `json:"id"`
	FirmID        int64     `json:"firm_id"`
	ClauseID      int64     `json:"clause_id"`
	VersionNumber int32     `json:"version_number"`
	Category      string    `json:"category"`
	Title         string    `json:"title"`
	Tags          string    `json:"tags" db:",default"`
	AppliesTo     *string   `json:"applies_to"`
	Body          string    `json:"body"`
	ChangeNote    *string   `json:"change_note"`
	CreatedByID   int64     `json:"created_by_id"`
	CreatedAt     time.Time `json:"created_at"`
}

// TableName is `document_clause_versions`.
func (DocumentClauseVersion) TableName() string { return "document_clause_versions" }

// DocumentTemplate is a document template header with a pointer to its published version.
type DocumentTemplate struct {
	ID                 int64     `json:"id"`
	FirmID             int64     `json:"firm_id"`
	Name               string    `json:"name"`
	DocumentType       string    `json:"document_type"`
	Restricted         bool      `json:"restricted" db:",default"`
	PublishedVersionID *int64    `json:"published_version_id"`
	Revision           int64     `json:"revision" db:",default"`
	CreatedByID        int64     `json:"created_by_id"`
	CreatedAt          time.Time `json:"created_at"`
	UpdatedAt          time.Time `json:"updated_at"`
}

// TableName is `document_templates`.
func (DocumentTemplate) TableName() string { return "document_templates" }

// DocumentTemplateVersion is an immutable snapshot of a template's source and pinned clauses.
type DocumentTemplateVersion struct {
	ID             int64     `json:"id"`
	FirmID         int64     `json:"firm_id"`
	TemplateID     int64     `json:"template_id"`
	VersionNumber  int32     `json:"version_number"`
	Source         string    `json:"source"`
	RequiredFields string    `json:"required_fields" db:",default"`
	ClauseRefs     string    `json:"clause_refs" db:",default"`
	ChangeNote     *string   `json:"change_note"`
	CreatedByID    int64     `json:"created_by_id"`
	CreatedAt      time.Time `json:"created_at"`
}

// TableName is `document_template_versions`.
func (DocumentTemplateVersion) TableName() string { return "document_template_versions" }

// DocumentGeneration records an idempotent draft generation attempt.
type DocumentGeneration struct {
	ID                int64                    `json:"id"`
	FirmID            int64                    `json:"firm_id"`
	RequestID         string                   `json:"request_id"`
	TemplateID        int64                    `json:"template_id"`
	TemplateVersionID int64                    `json:"template_version_id"`
	ClauseVersionIDs  string                   `json:"clause_version_ids" db:",default"`
	LegalCaseID       *int64                   `json:"legal_case_id"`
	ContactID         *int64                   `json:"contact_id"`
	VaultDocumentID   *int64                   `json:"vault_document_id"`
	ValuesEncrypted   *crypt.Encrypted[string] `json:"-" db:"values_encrypted"`
	CreatedByID       int64                    `json:"created_by_id"`
	CreatedAt         time.Time                `json:"created_at"`
	ScrubbedAt        *time.Time               `json:"scrubbed_at"`
}

// TableName is `document_generations`.
func (DocumentGeneration) TableName() string { return "document_generations" }
