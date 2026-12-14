package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
)

// ExpectedKinds are the document kinds a requirement can demand.
var ExpectedKinds = []string{
	"rg_cnh",
	"cpf",
	"comprovante_residencia",
	"procuracao",
	"contrato_social",
	"certidao",
	"comprovante_renda",
	"outro",
}

// DetectedKinds are the classifications returned by document validation.
var DetectedKinds = append(append([]string{}, ExpectedKinds...), "indeterminado")

// RequirementStatuses are the lifecycle states of a document requirement.
var RequirementStatuses = []string{
	"pendente",
	"recebido",
	"em_validacao",
	"validado",
	"requer_atencao",
	"recusado",
}

var expectedKindLabels = map[string]string{
	"rg_cnh":                 "RG / CNH",
	"cpf":                    "CPF",
	"comprovante_residencia": "Comprovante de residência",
	"procuracao":             "Procuração",
	"contrato_social":        "Contrato social",
	"certidao":               "Certidão",
	"comprovante_renda":      "Comprovante de renda",
	"outro":                  "Outro",
}

// ExpectedKindLabelPT returns the pt-BR display label for a document kind.
func ExpectedKindLabelPT(kind string) string {
	if label, ok := expectedKindLabels[kind]; ok {
		return label
	}

	return "Indeterminado"
}

// DocumentRequirement is a case-linked required client document checklist item.
type DocumentRequirement struct {
	ID                           int64                    `json:"id"`
	FirmID                       int64                    `json:"firm_id"`
	LegalCaseID                  int64                    `json:"legal_case_id"`
	ContactID                    int64                    `json:"contact_id"`
	VaultDocumentID              *int64                   `json:"vault_document_id"`
	LabelEncrypted               crypt.Encrypted[string]  `json:"-"`
	ExpectedKind                 string                   `json:"expected_kind"`
	MaxAgeDays                   *int32                   `json:"max_age_days"`
	Status                       string                   `json:"status"`
	ManualValidation             bool                     `json:"manual_validation" db:",default"`
	ReviewedByID                 *int64                   `json:"reviewed_by_id"`
	ReviewedAt                   *time.Time               `json:"reviewed_at"`
	ReviewNotesEncrypted         *crypt.Encrypted[string] `json:"-"`
	CreatedByID                  *int64                   `json:"created_by_id"`
	PortalRequested              bool                     `json:"portal_requested" db:",default"`
	PortalInstructionEncrypted   *crypt.Encrypted[string] `json:"-"`
	PortalDueOn                  *date.Date               `json:"portal_due_on"`
	PortalClientMessageEncrypted *crypt.Encrypted[string] `json:"-"`
	PortalNotifiedAt             *time.Time               `json:"portal_notified_at"`
	CreatedAt                    time.Time                `json:"created_at"`
	UpdatedAt                    time.Time                `json:"updated_at"`
}

// TableName is `document_requirements`.
func (DocumentRequirement) TableName() string { return "document_requirements" }

// DocumentValidationResult is an append-only validation finding for a DocumentRequirement.
type DocumentValidationResult struct {
	ID                  int64                    `json:"id"`
	FirmID              int64                    `json:"firm_id"`
	RequirementID       int64                    `json:"requirement_id"`
	VaultDocumentID     int64                    `json:"vault_document_id"`
	RequestedByID       *int64                   `json:"requested_by_id"`
	Outcome             string                   `json:"outcome"`
	DetectedKind        string                   `json:"detected_kind"`
	KindMatches         *bool                    `json:"kind_matches"`
	Legibility          string                   `json:"legibility"`
	DetectedIssueDate   *date.Date               `json:"detected_issue_date"`
	DetectedExpiryDate  *date.Date               `json:"detected_expiry_date"`
	AgeDays             *int32                   `json:"age_days"`
	WithinMaxAge        *bool                    `json:"within_max_age"`
	HolderNameMatches   string                   `json:"holder_name_matches"`
	Completeness        string                   `json:"completeness"`
	Confidence          string                   `json:"confidence"`
	IssuesJSONEncrypted crypt.Encrypted[string]  `json:"-"`
	SummaryEncrypted    *crypt.Encrypted[string] `json:"-"`
	Provider            *string                  `json:"provider"`
	Model               *string                  `json:"model"`
	FinishReason        *string                  `json:"finish_reason"`
	InputTokens         *int64                   `json:"input_tokens"`
	OutputTokens        *int64                   `json:"output_tokens"`
	ThoughtTokens       *int64                   `json:"thought_tokens"`
	TotalTokens         *int64                   `json:"total_tokens"`
	RequestID           *string                  `json:"request_id"`
	CreatedAt           time.Time                `json:"created_at"`
}

// TableName is `document_validation_results`.
func (DocumentValidationResult) TableName() string { return "document_validation_results" }
