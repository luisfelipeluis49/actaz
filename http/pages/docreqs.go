package pages

import "time"

// ExpectedKindOption is one selectable expected document kind in the case dossier.
type ExpectedKindOption struct {
	Value string `json:"value"`
	Label string `json:"label"`
}

// CaseContactOption is a selectable contact on a case document requirement.
type CaseContactOption struct {
	ID   int64  `json:"id"`
	Name string `json:"name"`
}

// CaseVaultOption is an existing visible Vault document attachable to a requirement.
type CaseVaultOption struct {
	ID       int64  `json:"id"`
	Title    string `json:"title"`
	MimeType string `json:"mime_type"`
}

// ValidationResultView is one append-only validation finding in the requirement history.
type ValidationResultView struct {
	ID                 int64     `json:"id"`
	VaultDocumentID    int64     `json:"vault_document_id"`
	Outcome            string    `json:"outcome"`
	DetectedKind       string    `json:"detected_kind"`
	DetectedKindLabel  string    `json:"detected_kind_label"`
	KindMatches        *bool     `json:"kind_matches"`
	Legibility         string    `json:"legibility"`
	DetectedIssueDate  *string   `json:"detected_issue_date"`
	DetectedExpiryDate *string   `json:"detected_expiry_date"`
	AgeDays            *int32    `json:"age_days"`
	WithinMaxAge       *bool     `json:"within_max_age"`
	HolderNameMatches  string    `json:"holder_name_matches"`
	Completeness       string    `json:"completeness"`
	Confidence         string    `json:"confidence"`
	Issues             []string  `json:"issues"`
	Summary            *string   `json:"summary"`
	Provider           *string   `json:"provider"`
	Model              *string   `json:"model"`
	RequestID          *string   `json:"request_id"`
	CreatedAt          time.Time `json:"created_at"`
}

// DocumentRequirementView is one case-linked required client document row.
type DocumentRequirementView struct {
	ID                  int64                  `json:"id"`
	Label               string                 `json:"label"`
	ExpectedKind        string                 `json:"expected_kind"`
	ExpectedKindLabel   string                 `json:"expected_kind_label"`
	MaxAgeDays          *int32                 `json:"max_age_days"`
	Status              string                 `json:"status"`
	ManualValidation    bool                   `json:"manual_validation"`
	ContactID           int64                  `json:"contact_id"`
	ContactName         *string                `json:"contact_name"`
	VaultDocumentID     *int64                 `json:"vault_document_id"`
	VaultDocumentTitle  *string                `json:"vault_document_title"`
	ReviewedByName      *string                `json:"reviewed_by_name"`
	ReviewedAt          *time.Time             `json:"reviewed_at"`
	ReviewNotes         *string                `json:"review_notes"`
	LatestResult        *ValidationResultView  `json:"latest_result"`
	History             []ValidationResultView `json:"history"`
	PortalRequested     bool                   `json:"portal_requested"`
	PortalInstruction   *string                `json:"portal_instruction"`
	PortalDueOn         *string                `json:"portal_due_on"`
	PortalClientMessage *string                `json:"portal_client_message"`
}
