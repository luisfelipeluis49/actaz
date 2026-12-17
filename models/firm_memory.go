package models

import (
	"time"

	"go.laravel.com/crypt"
)

// Firm memory scopes and review states (ADR 0049).
const (
	MemoryScopeFirm     = "firm"
	MemoryScopePersonal = "personal"

	MemoryApproved = "approved"
	MemoryProposed = "proposed"
	MemoryRejected = "rejected"
)

// RAG source kinds stored in rag_chunks.source_type.
const (
	RagSourceVaultDocument = "vault_document"
	RagSourceLegalCase     = "legal_case"
	RagSourcePublication   = "publication"
	RagSourceFirmMemory    = "firm_memory"
)

// FirmMemory is a firm-wide or personal memory entry for RAG and the agents.
// Agents only create `proposed` entries; a member approves them before they are
// indexed or returned in a search.
type FirmMemory struct {
	ID               int64                   `json:"id"`
	FirmID           int64                   `json:"firm_id"`
	UserID           *int64                  `json:"user_id"`
	LegalCaseID      *int64                  `json:"legal_case_id"`
	Scope            string                  `json:"scope"`
	Status           string                  `json:"status"`
	TitleEncrypted   crypt.Encrypted[string] `json:"-"`
	ContentEncrypted crypt.Encrypted[string] `json:"-"`
	ProposedByAgent  *string                 `json:"proposed_by_agent"`
	ApprovedByID     *int64                  `json:"approved_by_id"`
	ApprovedAt       *time.Time              `json:"approved_at"`
	CreatedAt        time.Time               `json:"created_at"`
	UpdatedAt        time.Time               `json:"updated_at"`
}

// TableName is `firm_memories`.
func (FirmMemory) TableName() string { return "firm_memories" }

// IsVisibleTo is true for a firm entry, or a personal entry of that member.
func (m FirmMemory) IsVisibleTo(userID int64) bool {
	return m.Scope == MemoryScopeFirm || (m.UserID != nil && *m.UserID == userID)
}

// IsValidMemoryScope reports whether scope is `firm` or `personal`.
func IsValidMemoryScope(scope string) bool {
	return scope == MemoryScopeFirm || scope == MemoryScopePersonal
}
