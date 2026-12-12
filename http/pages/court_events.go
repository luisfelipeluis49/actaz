package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// HearingView is a hearing as the page shows it: the São Paulo day and times,
// plus the `datetime-local` values the edit dialog starts from.
type HearingView struct {
	ID                int64     `json:"id"`
	LegalCaseID       int64     `json:"legal_case_id"`
	CaseTitle         *string   `json:"case_title"`
	CaseNumber        *string   `json:"case_number"`
	HearingType       string    `json:"hearing_type"`
	Mode              string    `json:"mode"`
	Status            string    `json:"status"`
	Date              date.Date `json:"date"`
	StartTime         string    `json:"start_time"`
	EndTime           *string   `json:"end_time"`
	StartsLocal       string    `json:"starts_local"`
	EndsLocal         *string   `json:"ends_local"`
	Location          *string   `json:"location"`
	Link              *string   `json:"link"`
	OutcomeNotes      *string   `json:"outcome_notes"`
	ResponsibleUserID *int64    `json:"responsible_user_id"`
	ResponsibleName   *string   `json:"responsible_name"`
}

// ExaminationView is an expert examination as the page shows it.
type ExaminationView struct {
	ID                   int64      `json:"id"`
	LegalCaseID          int64      `json:"legal_case_id"`
	CaseTitle            *string    `json:"case_title"`
	CaseNumber           *string    `json:"case_number"`
	ExpertName           string     `json:"expert_name"`
	Specialty            *string    `json:"specialty"`
	AppointmentOrderDate *date.Date `json:"appointment_order_date"`
	ExaminationDate      *date.Date `json:"examination_date"`
	ExaminationTime      *string    `json:"examination_time"`
	ExaminationLocal     *string    `json:"examination_local"`
	ExaminationPlace     *string    `json:"examination_place"`
	ReportDueOn          *date.Date `json:"report_due_on"`
	AssistantExpertName  *string    `json:"assistant_expert_name"`
	FeeCents             *int64     `json:"fee_cents"`
	Currency             string     `json:"currency"`
	Status               string     `json:"status"`
	Notes                *string    `json:"notes"`
	ResponsibleUserID    *int64     `json:"responsible_user_id"`
	ResponsibleName      *string    `json:"responsible_name"`
}

// CourtCaseOption is a case the dialogs may link.
type CourtCaseOption struct {
	ID         int64   `json:"id"`
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
}

// CourtEventFilters echoes the page's query string.
type CourtEventFilters struct {
	Kind              *string    `json:"kind"`
	Status            *string    `json:"status"`
	ResponsibleUserID *int64     `json:"responsible_user_id"`
	LegalCaseID       *int64     `json:"legal_case_id"`
	From              *date.Date `json:"from"`
	To                *date.Date `json:"to"`
}

// CourtEventPeriod is the range the page lists.
type CourtEventPeriod struct {
	Start date.Date `json:"start"`
	End   date.Date `json:"end"`
}

// CourtEventPermissions tells the page which actions to offer.
type CourtEventPermissions struct {
	CanManage          bool `json:"can_manage"`
	CanCreateDeadlines bool `json:"can_create_deadlines"`
}

// CourtEvents is the props of `Erp/Law/Hearings/Index`.
type CourtEvents struct {
	Firm         models.Firm              `json:"firm"`
	Filters      CourtEventFilters        `json:"filters"`
	Period       CourtEventPeriod         `json:"period"`
	Today        date.Date                `json:"today"`
	Hearings     []HearingView            `json:"hearings"`
	Examinations []ExaminationView        `json:"examinations"`
	Cases        []CourtCaseOption        `json:"cases"`
	Members      []team.MemberOption      `json:"members"`
	DerivedRules []models.ExaminationRule `json:"derived_rules"`
	Permissions  CourtEventPermissions    `json:"permissions"`
}

// Component is the page file under resources/js/pages.
func (CourtEvents) Component() string { return "Erp/Law/Hearings/Index" }

// CourtEventsSection is the "Audiências" and "Perícias" part of a case dossier.
type CourtEventsSection struct {
	Hearings           []HearingView            `json:"hearings"`
	Examinations       []ExaminationView        `json:"examinations"`
	Members            []team.MemberOption      `json:"members"`
	DerivedRules       []models.ExaminationRule `json:"derived_rules"`
	HearingRules       []models.HearingRule     `json:"hearing_rules"`
	CanManage          bool                     `json:"can_manage"`
	CanCreateDeadlines bool                     `json:"can_create_deadlines"`
}
