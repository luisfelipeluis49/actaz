package pages

import "github.com/luisfelipeluis49/actaz/models"

// Login is the props of `Auth/Login`: none.
type Login struct{}

// Component is the page file under resources/js/pages.
func (Login) Component() string { return "Auth/Login" }

// DashboardAlerts is the `stagnation_alerts` prop of the ERP dashboard.
type DashboardAlerts struct {
	OpenCount int        `json:"open_count"`
	Top       []AlertRow `json:"top"`
}

// PublicationOps is the `publication_ops` prop of the ERP dashboard.
type PublicationOps struct {
	MyPendingReviews int   `json:"my_pending_reviews"`
	MyReviews        []any `json:"my_reviews"`
	StaleTribunals   []any `json:"stale_tribunals"`
}

// Dashboard is the props of `Erp/Dashboard`.
type Dashboard struct {
	Firm             models.Firm      `json:"firm"`
	StagnationAlerts *DashboardAlerts `json:"stagnation_alerts"`
	PublicationOps   PublicationOps   `json:"publication_ops"`
}

// Component is the page file under resources/js/pages.
func (Dashboard) Component() string { return "Erp/Dashboard" }
