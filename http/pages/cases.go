package pages

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
)

// CaseRow is one line of the case list: the real text of a case the member may
// see, and its client and responsible lawyer by name.
type CaseRow struct {
	ID                   int64     `json:"id"`
	Title                string    `json:"title"`
	CaseType             string    `json:"case_type"`
	CaseNumber           *string   `json:"case_number"`
	Subject              *string   `json:"subject"`
	IsSealed             bool      `json:"is_sealed"`
	ConfidentialityLevel string    `json:"confidentiality_level"`
	Status               string    `json:"status"`
	PracticeArea         *string   `json:"practice_area"`
	Court                *string   `json:"court"`
	ClientName           *string   `json:"client_name"`
	ResponsibleName      *string   `json:"responsible_name"`
	UpdatedAt            time.Time `json:"updated_at"`
}

// CaseFilters echoes the list's query string.
type CaseFilters struct {
	Q                 string  `json:"q"`
	Status            *string `json:"status"`
	CaseType          *string `json:"case_type"`
	PracticeArea      *string `json:"practice_area"`
	ResponsibleUserID *int64  `json:"responsible_user_id"`
	Page              int     `json:"page"`
}

// Person is an id and a name for a select.
type Person struct {
	ID   int64  `json:"id"`
	Name string `json:"name"`
}

// SelectOption is a value and a label for a select.
type SelectOption struct {
	Value string `json:"value"`
	Label string `json:"label"`
}

// Cases is the props of `Erp/Law/Cases/Index`.
type Cases struct {
	Firm          models.Firm                    `json:"firm"`
	Cases         *pagination.Paginator[CaseRow] `json:"cases"`
	Filters       CaseFilters                    `json:"filters"`
	Members       []Person                       `json:"members"`
	PracticeAreas []SelectOption                 `json:"practice_areas"`
	CanManage     bool                           `json:"can_manage"`
}

// Component is the page file under resources/js/pages.
func (Cases) Component() string { return "Erp/Law/Cases/Index" }

// CaseView is a case as the pages receive it: only for a case the member may
// see. Fee columns stay on the server.
type CaseView struct {
	ID                   int64      `json:"id"`
	IsSealed             bool       `json:"is_sealed"`
	ConfidentialityLevel string     `json:"confidentiality_level"`
	CaseType             string     `json:"case_type"`
	Title                string     `json:"title"`
	Status               string     `json:"status"`
	CaseNumber           *string    `json:"case_number"`
	Court                *string    `json:"court"`
	CourtUnit            *string    `json:"court_unit"`
	District             *string    `json:"district"`
	State                *string    `json:"state"`
	Instance             *string    `json:"instance"`
	Phase                *string    `json:"phase"`
	PracticeArea         *string    `json:"practice_area"`
	Subject              *string    `json:"subject"`
	OpposingParty        *string    `json:"opposing_party"`
	CauseValueCents      *int64     `json:"cause_value_cents"`
	CauseValue           *string    `json:"cause_value"`
	OpenedOn             *date.Date `json:"opened_on"`
	ClosedOn             *date.Date `json:"closed_on"`
	Description          *string    `json:"description"`
	ContactID            *int64     `json:"contact_id"`
	ResponsibleUserID    *int64     `json:"responsible_user_id"`
	Outcome              *string    `json:"outcome"`
	OutcomeAt            *date.Date `json:"outcome_at"`
	OutcomeAmount        *string    `json:"outcome_amount"`
	Revision             int64      `json:"revision"`
	CreatedAt            time.Time  `json:"created_at"`
	UpdatedAt            time.Time  `json:"updated_at"`
}

// CaseForm is the props of `Erp/Law/Cases/Form` (create when LegalCase is nil).
type CaseForm struct {
	Firm            models.Firm    `json:"firm"`
	LegalCase       *CaseView      `json:"legal_case"`
	Clients         []Person       `json:"clients"`
	Members         []Person       `json:"members"`
	PracticeAreas   []SelectOption `json:"practice_areas"`
	CanManageSealed bool           `json:"can_manage_sealed"`
}

// Component is the page file under resources/js/pages.
func (CaseForm) Component() string { return "Erp/Law/Cases/Form" }
