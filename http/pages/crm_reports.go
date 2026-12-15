package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmreports"
)

// CrmReportFilters is the filter state echoed to Erp/Crm/Reports.
type CrmReportFilters struct {
	De    string  `json:"de"`
	Ate   string  `json:"ate"`
	Area  *string `json:"area"`
	Canal *string `json:"canal"`
}

// CrmReports is the props of `Erp/Crm/Reports`.
type CrmReports struct {
	Firm    models.Firm        `json:"firm"`
	Filters CrmReportFilters   `json:"filters"`
	Report  crmreports.Summary `json:"report"`
}

// Component is the page file under resources/js/pages.
func (CrmReports) Component() string { return "Erp/Crm/Reports" }
