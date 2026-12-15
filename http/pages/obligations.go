package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/obligations"
)

// ObligationFilters is the filter state echoed to Erp/Law/Vencimentos/Index.
type ObligationFilters struct {
	Kind        *string `json:"kind"`
	Responsible *string `json:"responsible"`
	Case        *string `json:"case"`
	Status      *string `json:"status"`
	Obligation  *int64  `json:"obligation"`
}

// ObligationRow is one obligation row enriched with urgency group and context labels.
type ObligationRow struct {
	obligations.ObligationView
	DaysUntil       int64   `json:"days_until"`
	Group           string  `json:"group"`
	CaseLabel       *string `json:"case_label"`
	ResponsibleName *string `json:"responsible_name"`
	CanAct          bool    `json:"can_act"`
	CanReassign     bool    `json:"can_reassign"`
}

// ObligationChoice is a select option for obligation kinds.
type ObligationChoice struct {
	Value string `json:"value"`
	Label string `json:"label"`
}

// ObligationMemberOption is a firm member select option.
type ObligationMemberOption struct {
	ID   int64  `json:"id"`
	Name string `json:"name"`
}

// ObligationCaseOption is a visible case select option.
type ObligationCaseOption struct {
	ID    int64  `json:"id"`
	Label string `json:"label"`
}

// VencimentosIndex is the props of `Erp/Law/Vencimentos/Index`.
type VencimentosIndex struct {
	Firm      models.Firm              `json:"firm"`
	Rows      []ObligationRow          `json:"rows"`
	Total     int                      `json:"total"`
	Truncated bool                     `json:"truncated"`
	Filters   ObligationFilters        `json:"filters"`
	Kinds     []ObligationChoice       `json:"kinds"`
	Members   []ObligationMemberOption `json:"members"`
	Cases     []ObligationCaseOption   `json:"cases"`
	CanManage bool                     `json:"can_manage"`
	Today     date.Date                `json:"today"`
}

// Component is the page file under resources/js/pages.
func (VencimentosIndex) Component() string { return "Erp/Law/Vencimentos/Index" }
