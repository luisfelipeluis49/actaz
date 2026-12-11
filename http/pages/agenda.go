package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/agenda"
)

// AgendaFilters are the filters the board applied, echoed back to the page.
type AgendaFilters struct {
	Area        string     `json:"area"`
	View        string     `json:"view"`
	Assignee    *string    `json:"assignee"`
	From        *date.Date `json:"from"`
	To          *date.Date `json:"to"`
	LegalCaseID *int64     `json:"legal_case_id"`
	Week        *date.Date `json:"week"`
}

// DateRange is the first and last local day of the items shown.
type DateRange struct {
	Start date.Date `json:"start"`
	End   date.Date `json:"end"`
}

// AgendaPermissions tells the page which controls to offer.
type AgendaPermissions struct {
	CanManage    bool `json:"can_manage"`
	CanViewCases bool `json:"can_view_cases"`
}

// AgendaIndex is the props of `Erp/Agenda/Index`, shared by the CRM, Jurídico
// and ADM routes.
type AgendaIndex struct {
	Firm          models.Firm           `json:"firm"`
	RouteArea     string                `json:"route_area"`
	Filters       AgendaFilters         `json:"filters"`
	Range         DateRange             `json:"range"`
	Today         date.Date             `json:"today"`
	Tasks         []agenda.TaskCard     `json:"tasks"`
	Items         []agenda.Item         `json:"items"`
	Members       []agenda.MemberOption `json:"members"`
	Cases         []agenda.CaseOption   `json:"cases"`
	CurrentUserID int64                 `json:"current_user_id"`
	Permissions   AgendaPermissions     `json:"permissions"`
}

// Component is the page file under resources/js/pages.
func (AgendaIndex) Component() string { return "Erp/Agenda/Index" }
