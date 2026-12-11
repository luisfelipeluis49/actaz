// Package dashboard serves the ERP landing page.
package dashboard

import (
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Show renders Erp/Dashboard for the firm of the signed-in member. The alert
// and publication counters stay empty until their modules are ported.
func Show(r *web.Request) *web.Response {
	firm := tenancy.CurrentFirm(r)

	return pages.Render(r, pages.Dashboard{
		Firm:             *firm,
		StagnationAlerts: pages.DashboardAlerts{Top: []any{}},
		PublicationOps:   pages.PublicationOps{MyReviews: []any{}, StaleTribunals: []any{}},
	})
}
