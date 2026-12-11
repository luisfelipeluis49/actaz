// Package jurimetrics serves the jurimetrics page (#71, ADR 0071): the firm's own
// outcome history and an empirical estimate for one open case. `jurimetria.ver`
// gates the page before the query string is read. Everything comes from cases the
// viewer may see, groups under five cases are dropped, and an estimate needs ten
// similar cases decided on the merits. Statistics only: no model, no LLM, and
// nothing here is legal advice.
package jurimetrics

import (
	"strconv"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/jurimetrics"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/reportperiod"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const maxOpenCases = 300

// Query is the page's query string.
type Query struct {
	De          *string `json:"de"`
	Ate         *string `json:"ate"`
	Responsavel *string `json:"responsavel"`
	Processo    *string `json:"processo"`
}

// Index renders Erp/Law/Jurimetria/Index.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewJurimetrics()); err != nil {
		return web.Fail(err)
	}
	query, err := r.Query[Query]()
	if err != nil {
		return web.Fail(err)
	}
	page, refusal := build(r, query)
	if refusal != nil {
		return refusal
	}

	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func build(r *web.Request, q Query) (pages.Jurimetrics, *web.Response) {
	today := agenda.Today(r)
	period, errs := reportperiod.Parse(q.De, q.Ate, date.Date{Year: today.Year, Month: today.Month, Day: 1})
	responsible, failed := responsibleOf(q.Responsavel)
	if len(errs) > 0 {
		return pages.Jurimetrics{}, web.InvalidErrors(errs)
	}
	if failed != nil {
		return pages.Jurimetrics{}, failed
	}

	return assemble(r, q, period, responsible)
}

// responsibleOf reads the optional member id; blank means every member.
func responsibleOf(text *string) (*int64, *web.Response) {
	if text == nil {
		return nil, nil
	}
	id, err := strconv.ParseInt(*text, 10, 64)
	if err != nil {
		return nil, web.Invalid("responsavel", "Selecione um responsável válido.")
	}

	return &id, nil
}

func assemble(r *web.Request, q Query, period reportperiod.Period, responsible *int64) (pages.Jurimetrics, *web.Response) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return pages.Jurimetrics{}, web.Fail(err)
	}
	all, err := jurimetrics.LoadFacts(r, viewer)
	if err != nil {
		return pages.Jurimetrics{}, web.Fail(err)
	}
	estimate, refusal := estimateOf(r, q.Processo, all)
	if refusal != nil {
		return pages.Jurimetrics{}, refusal
	}

	return finish(r, period, responsible, all, estimate)
}

func finish(r *web.Request, period reportperiod.Period, responsible *int64, all []jurimetrics.Fact, estimate *pages.EstimateView) (pages.Jurimetrics, *web.Response) {
	members, err := team.Members(r, tenancy.FirmID(r))
	if err != nil {
		return pages.Jurimetrics{}, web.Fail(err)
	}
	open, err := openCases(r)
	if err != nil {
		return pages.Jurimetrics{}, web.Fail(err)
	}
	facts := jurimetrics.Filter(all, period.From.In(time.UTC), period.Until.In(time.UTC), responsible)
	lookup := jurimetrics.Lookup{Members: namesOf(members), AreaTitle: areaTitle}

	return pages.Jurimetrics{
		Firm: *tenancy.CurrentFirm(r), Filters: filtersOf(period, responsible, estimate), Members: members, Overview: lookup.Overview(facts),
		OpenCases: open, Estimate: estimate, MinCell: jurimetrics.MinCell, MinSample: jurimetrics.MinSample,
	}, nil
}

func filtersOf(period reportperiod.Period, responsible *int64, estimate *pages.EstimateView) pages.JurimetricsFilters {
	filters := pages.JurimetricsFilters{De: period.De(), Ate: period.Ate(), Responsavel: responsible}
	if estimate != nil {
		filters.Processo = &estimate.CaseID
	}

	return filters
}

func namesOf(members []team.MemberOption) map[int64]string {
	names := make(map[int64]string, len(members))
	for _, m := range members {
		names[m.ID] = m.Name
	}

	return names
}

func areaTitle(slug string) string {
	if area, ok := practiceareas.Find(slug); ok {
		return area.Title
	}

	return slug
}

// estimateOf is the estimate for one open case. A case the viewer may not see,
// another firm's or a missing one is a 404 before any number is computed, so
// the page never tells a sealed case from one that does not exist.
func estimateOf(r *web.Request, text *string, facts []jurimetrics.Fact) (*pages.EstimateView, *web.Response) {
	if text == nil {
		return nil, nil
	}
	id, err := strconv.ParseInt(*text, 10, 64)
	if err != nil {
		return nil, web.Invalid("processo", "Selecione um processo válido.")
	}
	row, err := disclosable(r, id)
	if err != nil {
		return nil, web.Fail(err)
	}
	if row.Status != "active" && row.Status != "suspended" {
		return nil, web.Invalid("processo", "A estimativa vale apenas para processos em andamento.")
	}

	return &pages.EstimateView{CaseID: id, Estimate: jurimetrics.EstimateFor(facts, id, row.PracticeArea, row.Court)}, nil
}

// disclosable is the case when the viewer may see it and may view cases at all, else a 404.
func disclosable(r *web.Request, id int64) (*models.LegalCase, error) {
	row, err := legalcase.FindVisible(r, id)
	if err == nil && !tenancy.Can(r, policies.PermissionCasesView) {
		err = auth.DenyAsNotFound()
	}

	return row, err
}

// openCases are the open cases the viewer may see, newest first.
func openCases(r *web.Request) ([]pages.OpenCase, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(r)
	rows, err := model.Query[models.LegalCase]().WhereEq("firm_id", viewer.FirmID).WhereRaw("id IN ("+visible+")", args...).
		WhereIn("status", []string{"active", "suspended"}).WhereNull("outcome").OrderByDesc("id").Limit(maxOpenCases).Get(r)
	cases := make([]pages.OpenCase, 0, len(rows))
	for _, c := range rows {
		cases = append(cases, pages.OpenCase{ID: c.ID, Title: c.Title, PracticeArea: c.PracticeArea, Court: c.Court})
	}

	return cases, err
}
