// Package cadernoruns serves the DJEN caderno reconciliation audit (#89) for
// administrators (law.publications.audit).
package cadernoruns

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const auditLimit = 200

// Index renders Erp/Law/Publications/Cadernos for the firm's reconciliation audit.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.AuditPublications()); err != nil {
		return web.Fail(err)
	}
	runs, err := model.Query[models.CadernoRun]().Scope(tenancy.InCurrentFirm[models.CadernoRun](r)).
		OrderByDesc("caderno_date").OrderByDesc("id").Limit(auditLimit).Get(r)
	if err != nil {
		return web.Fail(err)
	}
	if runs == nil {
		runs = []models.CadernoRun{}
	}

	return pages.Render(r, pages.Cadernos{Firm: *tenancy.CurrentFirm(r), Runs: runs})
}
