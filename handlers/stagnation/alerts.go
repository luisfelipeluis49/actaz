// Package stagnation serves "Processos parados" (Jurídico, #31): the open and
// dismissed alerts, the dismissal with a reason, the firm's thresholds and the
// statutory stall periods of a case (#106).
package stagnation

import (
	"net/url"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/pagination"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/stagnation"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	perPage      = 25
	dashboardTop = 5
	rulesPath    = "/erp/juridico/processos-parados/regras"
)

// Filters are the list's query string. Scope "mine" lists the alerts whose
// responsible lawyer is the member; "all" lists every alert the member may see.
type Filters struct {
	Scope        string  `json:"scope"`
	Status       string  `json:"status"`
	PracticeArea *string `json:"practice_area"`
}

// Rules bounds the filters.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Scope, rule.In("mine", "all")),
		rule.Field(&f.Status, rule.In("open", "dismissed")),
		rule.Field(&f.PracticeArea, rule.Max(100)),
	)
}

// Index renders Erp/Law/Stagnation/Index.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewAlerts()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := alertsPage(r, filters.withDefaults())
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

// withDefaults is the "mine" scope and the open status when the query has none.
func (f Filters) withDefaults() Filters {
	if f.Scope == "" {
		f.Scope = "mine"
	}
	if f.Status == "" {
		f.Status = models.AlertOpen
	}

	return f
}

func alertsPage(r *web.Request, f Filters) (pages.Stagnation, error) {
	list, err := listAlerts(r, f)
	if err != nil {
		return pages.Stagnation{}, err
	}
	rows, err := rowsOf(r, list.Items())

	return pages.Stagnation{
		Firm: *tenancy.CurrentFirm(r), Alerts: list.Map(rowAt(rows)), PracticeAreas: areaOptions(),
		Filters:        pages.AlertFilters{Scope: f.Scope, Status: f.Status, PracticeArea: f.PracticeArea, Page: r.Page(perPage).Number},
		CanManageRules: tenancy.Can(r, policies.PermissionStagnationManage),
		Today:          stagnation.SaoPauloDate(date.Now(r)),
	}, err
}

// rowAt maps the page's alerts to rows in order: rows has one entry per alert.
func rowAt(rows []pages.AlertRow) func(models.StagnationAlert) pages.AlertRow {
	next := 0

	return func(models.StagnationAlert) pages.AlertRow {
		row := rows[next]
		next++

		return row
	}
}

// visibleAlerts are the firm's alerts on cases the member may see (sealed-case helpers, #28).
func visibleAlerts(r *web.Request) (*model.Builder[models.StagnationAlert], error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(r)

	return model.Query[models.StagnationAlert]().WhereEq("firm_id", viewer.FirmID).WhereRaw("legal_case_id IN ("+visible+")", args...), nil
}

func listAlerts(r *web.Request, f Filters) (*pagination.Paginator[models.StagnationAlert], error) {
	q, err := visibleAlerts(r)
	if err != nil {
		return nil, err
	}
	list, err := filtered(r, q, f).OrderByDesc("days_without_movement").OrderByDesc("id").Paginate(r, r.Page(perPage))
	if err != nil {
		return nil, err
	}

	return list.Appends(f.values()), nil
}

// filtered applies the status, scope and practice-area filters.
func filtered(r *web.Request, q *model.Builder[models.StagnationAlert], f Filters) *model.Builder[models.StagnationAlert] {
	q = q.WhereEq("status", f.Status)
	if f.Scope == "mine" {
		q = q.WhereEq("responsible_user_id", models.CurrentUser(r).ID)
	}
	if f.PracticeArea != nil && *f.PracticeArea != "" {
		q = q.WhereRaw("legal_case_id IN (SELECT id FROM legal_cases WHERE firm_id = ? AND practice_area = ?)", tenancy.FirmID(r), *f.PracticeArea)
	}

	return q
}

func (f Filters) values() url.Values {
	values := url.Values{"scope": {f.Scope}, "status": {f.Status}}
	if f.PracticeArea != nil {
		values.Set("practice_area", *f.PracticeArea)
	}

	return values
}

// Summary is the dashboard widget's data: the member's open alerts as the
// responsible lawyer. It is nil without `law.cases.view`, so the dashboard
// never fails over it.
func Summary(r *web.Request) (*pages.DashboardAlerts, error) {
	if !tenancy.Can(r, policies.PermissionCasesView) {
		return nil, nil
	}
	q, err := visibleAlerts(r)
	if err != nil {
		return nil, err
	}
	mine := q.WhereEq("status", models.AlertOpen).WhereEq("responsible_user_id", models.CurrentUser(r).ID)

	return summaryOf(r, mine)
}

func summaryOf(r *web.Request, mine *model.Builder[models.StagnationAlert]) (*pages.DashboardAlerts, error) {
	count, err := mine.Count(r)
	if err != nil {
		return nil, err
	}
	top, err := mine.OrderByDesc("days_without_movement").OrderByDesc("id").Limit(dashboardTop).Get(r)
	if err != nil {
		return nil, err
	}
	rows, err := rowsOf(r, top)

	return &pages.DashboardAlerts{OpenCount: int(count), Top: rows}, err
}
