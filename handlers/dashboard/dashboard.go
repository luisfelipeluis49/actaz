// Package dashboard serves the ERP landing page.
package dashboard

import (
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/stagnation"
	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Show renders Erp/Dashboard for the firm of the signed-in member. The
// publication counters stay empty until their modules are ported.
func Show(r *web.Request) *web.Response {
	alerts, err := stagnation.Summary(r)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.Dashboard{
		Firm:             *tenancy.CurrentFirm(r),
		StagnationAlerts: alerts,
		PublicationOps:   pages.PublicationOps{MyReviews: []any{}, StaleTribunals: []any{}},
	})
}
