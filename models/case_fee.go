package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
)

// CaseFeeAgreement is a versioned fee agreement on a legal case.
type CaseFeeAgreement struct {
	ID                       int64                   `json:"id"`
	FirmID                   int64                   `json:"firm_id"`
	LegalCaseID              int64                   `json:"legal_case_id"`
	ClientContactID          *int64                  `json:"client_contact_id"`
	Version                  int32                   `json:"version"`
	SupersedesID             *int64                  `json:"supersedes_id"`
	FeeKind                  string                  `json:"fee_kind"`
	AmountCents              *int64                  `json:"amount_cents"`
	SuccessBps               *int32                  `json:"success_bps"`
	MinimumCents             *int64                  `json:"minimum_cents"`
	HourlyConfigID           *int64                  `json:"hourly_config_id"`
	ContractReference        *crypt.Encrypted[string] `json:"-" db:"contract_reference_encrypted"`
	ContractReferenceDate    *date.Date              `json:"contract_reference_date"`
	ContractFiledOn          *date.Date              `json:"contract_filed_on"`
	RetentionClause          *crypt.Encrypted[string] `json:"-" db:"retention_clause_encrypted"`
	EffectiveOn              date.Date               `json:"effective_on"`
	CreatedBy                int64                   `json:"created_by"`
	CreatedAt                time.Time               `json:"created_at"`
}

// CaseFeeEvent is a fee recognition event (contratual, exito, sucumbencia).
type CaseFeeEvent struct {
	ID                      int64                    `json:"id"`
	FirmID                  int64                    `json:"firm_id"`
	LegalCaseID             int64                    `json:"legal_case_id"`
	AgreementID             *int64                   `json:"agreement_id"`
	EventKind               string                   `json:"event_kind"`
	AmountCents             int64                    `json:"amount_cents"`
	Stage                   string                   `json:"stage"`
	RecognitionOn           date.Date                `json:"recognition_on"`
	ClientContactID         *int64                   `json:"client_contact_id"`
	OpposingContactID       *int64                   `json:"opposing_contact_id"`
	ResponsibleMembershipID *int64                   `json:"responsible_membership_id"`
	ReceivableTitleID       *int64                   `json:"receivable_title_id"`
	SettlementID            *int64                   `json:"settlement_id"`
	EvidenceReference       *crypt.Encrypted[string] `json:"-" db:"evidence_reference_encrypted"`
	CancelReason            *crypt.Encrypted[string] `json:"-" db:"cancel_reason_encrypted"`
	CreatedBy               int64                    `json:"created_by"`
	CreatedAt               time.Time                `json:"created_at"`
	UpdatedAt               time.Time                `json:"updated_at"`
}

// SucumbenciaSplitAgreement defines the firm/lawyer split for sucumbência.
type SucumbenciaSplitAgreement struct {
	ID              int64                   `json:"id"`
	FirmID          int64                   `json:"firm_id"`
	MemberID        int64                   `json:"member_id"`
	FirmBps         int32                   `json:"firm_bps"`
	LawyerBps       int32                   `json:"lawyer_bps"`
	SignedReference crypt.Encrypted[string] `json:"-" db:"signed_reference_encrypted"`
	ValidFrom       date.Date               `json:"valid_from"`
	ValidUntil      *date.Date              `json:"valid_until"`
	CreatedBy       int64                   `json:"created_by"`
	CreatedAt       time.Time               `json:"created_at"`
}
