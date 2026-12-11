package pages

import (
	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
)

// ContactRow is one line of the contact list.
type ContactRow struct {
	ID          int64   `json:"id"`
	Name        string  `json:"name"`
	Email       *string `json:"email"`
	Phone       *string `json:"phone"`
	ContactType string  `json:"contact_type"`
	Status      string  `json:"status"`
	Source      string  `json:"source"`
}

// ContactFilters echoes the list's filters.
type ContactFilters struct {
	Q      string `json:"q"`
	Type   string `json:"type"`
	Status string `json:"status"`
	Source string `json:"source"`
}

// Contacts is the props of `Erp/Crm/Contacts`.
type Contacts struct {
	Firm      models.Firm                       `json:"firm"`
	Contacts  *pagination.Paginator[ContactRow] `json:"contacts"`
	Filters   ContactFilters                    `json:"filters"`
	CanCreate bool                              `json:"can_create"`
}

// Component is the page file under resources/js/pages.
func (Contacts) Component() string { return "Erp/Crm/Contacts" }

// Triage is the props of `Erp/Crm/Triage`.
type Triage struct {
	Firm        models.Firm `json:"firm"`
	LegalTriage bool        `json:"legal_triage"`
}

// Component is the page file under resources/js/pages.
func (Triage) Component() string { return "Erp/Crm/Triage" }
