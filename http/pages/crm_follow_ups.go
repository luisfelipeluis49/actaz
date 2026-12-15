package pages

import (
	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
)

// FollowUpFilters is the filter state echoed to Erp/Crm/FollowUps.
type FollowUpFilters struct {
	Status      string `json:"status"`
	Responsible string `json:"responsible"`
}

// FollowUps is the props of `Erp/Crm/FollowUps`.
type FollowUps struct {
	Firm      models.Firm                                  `json:"firm"`
	FollowUps *pagination.Paginator[crmfunnel.FollowUpRow] `json:"follow_ups"`
	Filters   FollowUpFilters                              `json:"filters"`
	ViewAll   bool                                         `json:"view_all"`
	Members   []crmfunnel.EligibleMember                   `json:"members"`
}

// Component is the page file under resources/js/pages.
func (FollowUps) Component() string { return "Erp/Crm/FollowUps" }
