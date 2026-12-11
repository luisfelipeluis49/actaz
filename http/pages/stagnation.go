package pages

import (
	"go.laravel.com/date"
	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

// AlertRow is one stagnation alert as the page shows it (resources/js/components/stagnation/types.ts).
type AlertRow struct {
	ID                  int64      `json:"id"`
	LegalCaseID         int64      `json:"legal_case_id"`
	CaseTitle           string     `json:"case_title"`
	CaseNumber          *string    `json:"case_number"`
	PracticeArea        *string    `json:"practice_area"`
	ResponsibleName     *string    `json:"responsible_name"`
	LastMovementOn      date.Date  `json:"last_movement_on"`
	DaysWithoutMovement int32      `json:"days_without_movement"`
	ThresholdDays       int32      `json:"threshold_days"`
	Status              string     `json:"status"`
	Kind                string     `json:"kind"`
	Stage               *string    `json:"stage"`
	LegalDate           *date.Date `json:"legal_date"`
	DismissedReason     *string    `json:"dismissed_reason"`
	DismissedUntil      *date.Date `json:"dismissed_until"`
	CanDismiss          bool       `json:"can_dismiss"`
}

// AlertFilters echoes the list's query string.
type AlertFilters struct {
	Scope        string  `json:"scope"`
	Status       string  `json:"status"`
	PracticeArea *string `json:"practice_area"`
	Page         int     `json:"page"`
}

// Stagnation is the props of `Erp/Law/Stagnation/Index`.
type Stagnation struct {
	Firm           models.Firm                     `json:"firm"`
	Alerts         *pagination.Paginator[AlertRow] `json:"alerts"`
	Filters        AlertFilters                    `json:"filters"`
	PracticeAreas  []SelectOption                  `json:"practice_areas"`
	CanManageRules bool                            `json:"can_manage_rules"`
	Today          date.Date                       `json:"today"`
}

// Component is the page file under resources/js/pages.
func (Stagnation) Component() string { return "Erp/Law/Stagnation/Index" }

// RuleRow is one threshold on the rules page.
type RuleRow struct {
	ID           int64   `json:"id"`
	PracticeArea *string `json:"practice_area"`
	Label        string  `json:"label"`
	Days         int32   `json:"days"`
}

// StagnationRules is the props of `Erp/Law/Stagnation/Rules`.
type StagnationRules struct {
	Firm          models.Firm    `json:"firm"`
	Rules         []RuleRow      `json:"rules"`
	PracticeAreas []SelectOption `json:"practice_areas"`
}

// Component is the page file under resources/js/pages.
func (StagnationRules) Component() string { return "Erp/Law/Stagnation/Rules" }

// StallAlert is an open alert on the case page's stall-periods section.
type StallAlert struct {
	ID                  int64      `json:"id"`
	Kind                string     `json:"kind"`
	Stage               *string    `json:"stage"`
	LastMovementOn      date.Date  `json:"last_movement_on"`
	DaysWithoutMovement int32      `json:"days_without_movement"`
	LegalDate           *date.Date `json:"legal_date"`
}

// StallPeriods is the `stall_periods` prop of the case page (#106).
type StallPeriods struct {
	EnforcementKind            *string             `json:"enforcement_kind"`
	UnsuccessfulAttemptKnownOn *date.Date          `json:"unsuccessful_attempt_known_on"`
	PrescriptionYears          *int32              `json:"prescription_years"`
	EffectivePrescriptionYears *int                `json:"effective_prescription_years"`
	PlaintiffPendingSince      *date.Date          `json:"plaintiff_pending_since"`
	Dates                      *stallperiods.Dates `json:"dates"`
	Notes                      []stallperiods.Note `json:"notes"`
	Alerts                     []StallAlert        `json:"alerts"`
	CanManage                  bool                `json:"can_manage"`
	Today                      date.Date           `json:"today"`
}
