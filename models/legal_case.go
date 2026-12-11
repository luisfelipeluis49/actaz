package models

import (
	"fmt"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
)

// Confidentiality levels of a case. Sealed (is_sealed) always wins and reads as
// sigiloso.
const (
	LevelNormal       = "normal"
	LevelConfidential = "confidencial"
	LevelSealed       = "sigiloso"
)

// Case kinds.
const (
	CaseTypeJudicial      = "judicial"
	CaseTypeExtrajudicial = "extrajudicial"
)

// SealedTitle is the neutral title stored in the plain `title` column of a
// sealed case, so a query that forgets the visibility helper shows this rather
// than the real title.
const SealedTitle = "Processo sigiloso"

// CaseText is the free text of a case that is encrypted at rest when it is
// sealed (ADR 0014). It is the JSON the Rust app encrypted into `sealed_text`,
// so both apps read each other's rows.
type CaseText struct {
	Title         string  `json:"title"`
	CaseNumber    *string `json:"case_number"`
	Subject       *string `json:"subject"`
	OpposingParty *string `json:"opposing_party"`
	Description   *string `json:"description"`
}

// String never shows the text: a sealed case's content must not reach a log.
func (CaseText) String() string { return "CaseText([redacted])" }

// GoString is String for %#v.
func (t CaseText) GoString() string { return t.String() }

// Format keeps %v, %+v and %s from printing the text.
func (t CaseText) Format(f fmt.State, _ rune) { _, _ = f.Write([]byte(t.String())) }

// LegalCase is a judicial or extrajudicial matter (processo). The encrypted
// fields never reach JSON; read the text through legalcase.TextOf, not the
// plain columns, and only for a case the member may see.
type LegalCase struct {
	ID                    int64      `json:"id"`
	FirmID                int64      `json:"firm_id"`
	ContactID             *int64     `json:"contact_id"`
	ResponsibleUserID     *int64     `json:"responsible_user_id"`
	CaseNumber            *string    `json:"case_number"`
	Title                 string     `json:"title"`
	PracticeArea          *string    `json:"practice_area"`
	Court                 *string    `json:"court"`
	IsSealed              bool       `json:"is_sealed" db:",default"`
	ConfidentialityLevel  string     `json:"confidentiality_level" db:",default"`
	StrictSeal            bool       `json:"strict_seal" db:",default"`
	SecrecyLiftedOn       *date.Date `json:"secrecy_lifted_on"`
	SecrecyLiftedByUserID *int64     `json:"secrecy_lifted_by_user_id"`
	Status                string     `json:"status"`
	ContractedFeeCents    *int64     `json:"contracted_fee_cents"`
	Currency              string     `json:"currency" db:",default"`
	CaseType              string     `json:"case_type" db:",default"`
	CourtUnit             *string    `json:"court_unit"`
	District              *string    `json:"district"`
	State                 *string    `json:"state"`
	Instance              *string    `json:"instance"`
	Phase                 *string    `json:"phase"`
	Subject               *string    `json:"subject"`
	OpposingParty         *string    `json:"opposing_party"`
	CauseValueCents       *int64     `json:"cause_value_cents"`
	OpenedOn              *date.Date `json:"opened_on"`
	ClosedOn              *date.Date `json:"closed_on"`
	Description           *string    `json:"description"`
	CaseNumberIndex       *string    `json:"-" db:"case_number_index"`

	// Statutory stall periods (#106).
	EnforcementKind            *string    `json:"enforcement_kind"`
	UnsuccessfulAttemptKnownOn *date.Date `json:"unsuccessful_attempt_known_on"`
	PrescriptionYears          *int32     `json:"prescription_years"`
	PlaintiffPendingSince      *date.Date `json:"plaintiff_pending_since"`
	PortalEnabled              bool       `json:"portal_enabled" db:",default"`
	Outcome                    *string    `json:"outcome"`
	OutcomeAt                  *date.Date `json:"outcome_at"`
	OutcomeAmountCents         *int64     `json:"outcome_amount_cents"`
	Revision                   int64      `json:"revision" db:",default"`
	CreatedAt                  time.Time  `json:"created_at"`
	UpdatedAt                  time.Time  `json:"updated_at"`

	// Encrypted columns: never in JSON, never logged.
	SealedText          *crypt.Encrypted[CaseText] `json:"-" db:"sealed_text"`
	SecrecyLiftDecision *crypt.Encrypted[string]   `json:"-" db:"secrecy_lift_decision"`
	PortalStatusSummary *crypt.Encrypted[string]   `json:"-" db:"portal_status_summary_encrypted"`
}

// TableName is the plural table's real name.
func (LegalCase) TableName() string { return "legal_cases" }

// IsJudicial reports whether the case is a court case.
func (c LegalCase) IsJudicial() bool { return c.CaseType == CaseTypeJudicial }

// EffectiveConfidentiality is sigiloso for a sealed case, the stored level
// otherwise.
func (c LegalCase) EffectiveConfidentiality() string {
	if c.IsSealed {
		return LevelSealed
	}

	return c.ConfidentialityLevel
}

// CaseMember is a member on a case's allow-list (sealed or confidential cases).
type CaseMember struct {
	ID          int64     `json:"id"`
	FirmID      int64     `json:"firm_id"`
	LegalCaseID int64     `json:"legal_case_id"`
	UserID      int64     `json:"user_id"`
	AddedByID   *int64    `json:"added_by_id"`
	CreatedAt   time.Time `json:"created_at"`
	UpdatedAt   time.Time `json:"updated_at"`
}

// TableName is `case_members`.
func (CaseMember) TableName() string { return "case_members" }
