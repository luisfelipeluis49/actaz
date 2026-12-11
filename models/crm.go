package models

import (
	"time"

	"go.laravel.com/crypt"
)

// Contact is a lead or a client of a firm. Subject and description are the
// sealed triage text: encrypted at rest and never serialized.
type Contact struct {
	ID                    int64                    `json:"id"`
	FirmID                int64                    `json:"firm_id"`
	ContactType           ContactType              `json:"contact_type"`
	IsCompany             bool                     `json:"is_company" db:",default"`
	Status                ContactStatus            `json:"status"`
	Source                ContactSource            `json:"source"`
	Name                  string                   `json:"name"`
	Email                 *string                  `json:"email"`
	Phone                 *string                  `json:"phone"`
	Timezone              string                   `json:"timezone" db:",default"`
	Subject               *crypt.Encrypted[string] `json:"-"`
	Description           *crypt.Encrypted[string] `json:"-"`
	TaxDocument           *crypt.Encrypted[string] `json:"-" db:"tax_document_encrypted"`
	PrivacyAcknowledgedAt *time.Time               `json:"privacy_acknowledged_at"`
	LegalBasis            *string                  `json:"legal_basis"`
	AnonymizedAt          *time.Time               `json:"anonymized_at"`
	CreatedAt             time.Time                `json:"created_at"`
	UpdatedAt             time.Time                `json:"updated_at"`
}

// FunnelStage is one column of a firm's service funnel. Kind is open, won or
// lost; the database keeps one won and one lost stage per firm.
type FunnelStage struct {
	ID         int64     `json:"id"`
	FirmID     int64     `json:"firm_id"`
	Name       string    `json:"name"`
	Position   int       `json:"position"`
	Kind       StageKind `json:"kind"`
	LawyerOnly bool      `json:"lawyer_only" db:",default"`
}

// Opportunity is one legal matter of a contact on the funnel.
type Opportunity struct {
	ID                    int64             `json:"id"`
	FirmID                int64             `json:"firm_id"`
	ContactID             int64             `json:"contact_id"`
	StageID               int64             `json:"stage_id"`
	Title                 string            `json:"title"`
	PracticeArea          PracticeArea      `json:"practice_area" db:",default"`
	ResponsibleMemberID   *int64            `json:"responsible_member_id"`
	AssistantMembershipID *int64            `json:"assistant_membership_id"`
	Status                OpportunityStatus `json:"status" db:",default"`
	WonAt                 *time.Time        `json:"won_at"`
	LostAt                *time.Time        `json:"lost_at"`
	LossReason            *string           `json:"loss_reason"`
	CreatedAt             time.Time         `json:"created_at" db:",default"`
	UpdatedAt             time.Time         `json:"updated_at" db:",default"`
}

// FollowUp is an internal reminder to contact a lead, at most three per
// opportunity (ADR 0024).
type FollowUp struct {
	ID                  int64          `json:"id"`
	FirmID              int64          `json:"firm_id"`
	OpportunityID       int64          `json:"opportunity_id"`
	ContactID           int64          `json:"contact_id"`
	Sequence            int            `json:"sequence"`
	DueOn               time.Time      `json:"due_on"`
	Status              FollowUpStatus `json:"status" db:",default"`
	CancelReason        *string        `json:"cancel_reason"`
	ResponsibleMemberID *int64         `json:"responsible_member_id"`
	RemindedAt          *time.Time     `json:"reminded_at"`
	DoneByID            *int64         `json:"done_by_id"`
	DoneAt              *time.Time     `json:"done_at"`
	CancelledByID       *int64         `json:"cancelled_by_id"`
	CancelledAt         *time.Time     `json:"cancelled_at"`
	CreatedAt           time.Time      `json:"created_at" db:",default"`
	UpdatedAt           time.Time      `json:"updated_at" db:",default"`
}
