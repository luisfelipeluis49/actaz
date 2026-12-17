// Package casefees implements fee agreements, recognition events, and sucumbência ownership.
package casefees

// FeeAgreement is a versioned fee agreement on a legal case.
type FeeAgreement struct {
	ID                    int64   `json:"id"`
	LegalCaseID           int64   `json:"legal_case_id"`
	ClientContactID       *int64  `json:"client_contact_id"`
	Version               int32   `json:"version"`
	FeeKind               string  `json:"fee_kind"`
	AmountCents           *string `json:"amount_cents"`
	SuccessBps            *int32  `json:"success_bps"`
	MinimumCents          *string `json:"minimum_cents"`
	ContractReference     *string `json:"contract_reference"`
	ContractReferenceDate *string `json:"contract_reference_date"`
	ContractFiledOn       *string `json:"contract_filed_on"`
	HasRetentionClause    bool    `json:"has_retention_clause"`
	EffectiveOn           string  `json:"effective_on"`
	SupersedesID          *int64  `json:"supersedes_id"`
}

// FeeEvent is a fee recognition event with its linked titles.
type FeeEvent struct {
	ID                      int64           `json:"id"`
	LegalCaseID             int64           `json:"legal_case_id"`
	CaseReference           string          `json:"case_reference"`
	AgreementID             *int64          `json:"agreement_id"`
	EventKind               string          `json:"event_kind"`
	AmountCents             string          `json:"amount_cents"`
	Stage                   string          `json:"stage"`
	RecognitionOn           string          `json:"recognition_on"`
	ClientContactID         *int64          `json:"client_contact_id"`
	OpposingContactID       *int64          `json:"opposing_contact_id"`
	ResponsibleMembershipID *int64          `json:"responsible_membership_id"`
	ReceivableTitleID       *int64          `json:"receivable_title_id"`
	SettlementID            *int64          `json:"settlement_id"`
	Titles                  []FeeEventTitle `json:"titles"`
}

// FeeEventTitle is a finance title linked to a fee event.
type FeeEventTitle struct {
	ID             int64  `json:"id" db:"id"`
	FinanceTitleID int64  `json:"finance_title_id" db:"finance_title_id"`
	OwnerKind      string `json:"owner_kind" db:"owner_kind"`
	CategoryCode   string `json:"category_code" db:"category_code"`
	AmountCents    string `json:"amount_cents" db:"amount_cents"`
	Status         string `json:"status" db:"status"`
	PaidCents      string `json:"paid_cents" db:"paid_cents"`
	SupersedesID   *int64 `json:"supersedes_id" db:"supersedes_id"`
	IsCurrent      bool   `json:"is_current" db:"is_current"`
}

// FeeTransition is an audit row for a fee event stage transition.
type FeeTransition struct {
	ID                int64   `json:"id"`
	EventID           int64   `json:"event_id"`
	FromStage         *string `json:"from_stage"`
	ToStage           string  `json:"to_stage"`
	TransitionedOn    string  `json:"transitioned_on"`
	EvidenceReference *string `json:"evidence_reference"`
}

// SplitAgreement is a firm/lawyer sucumbência split agreement.
type SplitAgreement struct {
	ID              int64   `json:"id"`
	MemberID        int64   `json:"member_id"`
	MemberName      string  `json:"member_name"`
	Vinculo         string  `json:"vinculo"`
	FirmBps         int32   `json:"firm_bps"`
	LawyerBps       int32   `json:"lawyer_bps"`
	SignedReference string  `json:"signed_reference"`
	ValidFrom       string  `json:"valid_from"`
	ValidUntil      *string `json:"valid_until"`
}

// DistributionSummary summarizes sucumbência titles across visible cases.
type DistributionSummary struct {
	EventID        int64   `json:"event_id" db:"event_id"`
	LegalCaseID    int64   `json:"legal_case_id" db:"legal_case_id"`
	CaseReference  string  `json:"case_reference" db:"case_reference"`
	EventKind      string  `json:"event_kind" db:"event_kind"`
	Stage          string  `json:"stage" db:"stage"`
	OwnerKind      string  `json:"owner_kind" db:"owner_kind"`
	CategoryCode   string  `json:"category_code" db:"category_code"`
	FinanceTitleID *int64  `json:"finance_title_id" db:"finance_title_id"`
	AmountCents    string  `json:"amount_cents" db:"amount_cents"`
	MemberName     *string `json:"member_name" db:"member_name"`
}

// DestaqueRequest is a fee-lifting (destaque) request on a case.
type DestaqueRequest struct {
	ID                               int64  `json:"id"`
	AgreementID                      int64  `json:"agreement_id"`
	EventID                          int64  `json:"event_id"`
	Status                           string `json:"status"`
	LiftingReference                 string `json:"lifting_reference"`
	EndedMandateConfirmed            bool   `json:"ended_mandate_confirmed"`
	EndedMandate                     bool   `json:"ended_mandate"`
	IssuanceAlreadyRecorded          bool   `json:"issuance_already_recorded"`
	IssuanceAlreadyRecordedConfirmed bool   `json:"issuance_already_recorded_confirmed"`
}

// DestaqueWarnings carries confirmation flags for ready/protocolar.
type DestaqueWarnings struct {
	EndedMandate            bool
	IssuanceAlreadyRecorded bool
}

// ReciprocalObligation is a client-owed sucumbência obligation.
type ReciprocalObligation struct {
	ID                int64   `json:"id"`
	EventID           int64   `json:"event_id"`
	OpposingContactID int64   `json:"opposing_contact_id"`
	AmountCents       string  `json:"amount_cents"`
	RecordedOn        string  `json:"recorded_on"`
	EvidenceReference *string `json:"evidence_reference"`
}

// NewAgreement is the input to CreateAgreement.
type NewAgreement struct {
	CaseID                int64
	ClientContactID       *int64
	FeeKind               string
	AmountCents           *int64
	SuccessBps            *int32
	MinimumCents          *int64
	HourlyConfigID        *int64
	ContractReference     *string
	ContractReferenceDate *string
	ContractFiledOn       *string
	RetentionClause       *string
	EffectiveOn           string
	MembershipID          int64
	ActorID               int64
}

// NewFeeEvent is the input to CreateEvent.
type NewFeeEvent struct {
	CaseID                  int64
	AgreementID             *int64
	Kind                    string
	AmountCents             int64
	RecognitionOn           string
	ClientContactID         *int64
	OpposingContactID       *int64
	ResponsibleMembershipID *int64
	EvidenceReference       *string
	MembershipID            int64
	ActorID                 int64
}

// NewSplitAgreement is the input to CreateSplitAgreement.
type NewSplitAgreement struct {
	MemberID        int64
	FirmBps         int32
	LawyerBps       int32
	SignedReference string
	ValidFrom       string
	ValidUntil      *string
	MembershipID    int64
	ActorID         int64
}

// NewReciprocal is the input to CreateReciprocal.
type NewReciprocal struct {
	CaseID                  int64
	OpposingContactID       int64
	AmountToFirmCents       int64
	AmountFromClientCents   int64
	RecordedOn              string
	EvidenceReference       *string
	ResponsibleMembershipID *int64
	MembershipID            int64
	ActorID                 int64
}

type eventTitleSpec struct {
	owner       string
	memberID    *int64
	category    string
	amountCents int64
}
