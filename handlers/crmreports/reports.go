// Package crmreports serves the CRM conversion reports page (#38, ADR 0033).
package crmreports

import (
	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmreports"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Index handles GET /erp/crm/relatorios.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCrmReports()); err != nil {
		return web.Fail(err)
	}
	page, err := buildReportPage(r)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildReportPage(r *web.Request) (pages.CrmReports, error) {
	raw, err := r.Query[crmreports.RawFilters]()
	if err != nil {
		return pages.CrmReports{}, err
	}
	filters, err := crmreports.ParseFilters(raw, crmreports.CurrentMonth(r))
	if err != nil {
		return pages.CrmReports{}, err
	}
	firm := *tenancy.CurrentFirm(r)
	report, err := crmreports.SummaryFor(r, firm.ID, filters)
	if err != nil {
		return pages.CrmReports{}, err
	}

	return pages.CrmReports{
		Firm: firm, Report: report,
		Filters: pages.CrmReportFilters{De: filters.De(), Ate: filters.Ate(), Area: filters.Area, Canal: filters.Channel},
	}, nil
}
