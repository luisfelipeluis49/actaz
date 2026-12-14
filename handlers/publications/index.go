package publications

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/pagination"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	pubs "github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const perPage = 25

// Index renders Erp/Law/Publications/Index: the firm's publications on cases the
// member may see, under one of the inbox filters.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewPublications()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	if filters.Status == "" {
		filters.Status = "pending"
	}
	page, err := indexPage(r, filters)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

func indexPage(r *web.Request, f Filters) (pages.Publications, error) {
	cases, err := visibleCases(r)
	if err != nil {
		return pages.Publications{}, err
	}
	counts, err := filterCounts(r)
	if err != nil {
		return pages.Publications{}, err
	}
	list, err := listing(r, f.Status)
	if err != nil {
		return pages.Publications{}, err
	}

	return buildPublicationsPage(r, f, cases, counts, list)
}

func buildPublicationsPage(r *web.Request, f Filters, cases []legalcase.CaseOption, counts []pages.PublicationFilterCount, list *pagination.Paginator[models.Publication]) (pages.Publications, error) {
	rows, err := rowsOf(r, list.Items(), cases)
	if err != nil {
		return pages.Publications{}, err
	}
	threshold := services.From(r).Settings.Djen.FreshnessBusinessDays
	stale, err := pubs.StaleTribunalsToday(r, models.CurrentUser(r).ID, tenancy.FirmID(r), threshold)
	if err != nil {
		return pages.Publications{}, err
	}

	return pages.Publications{
		Firm: *tenancy.CurrentFirm(r), Publications: list.Map(rowAt(rows)), Counts: counts, StaleTribunals: stale,
		CanAudit: tenancy.Can(r, models.PermissionPublicationsAudit), Filters: pages.PublicationFilters{Status: f.Status, Page: r.Page(perPage).Number},
	}, nil
}

func listing(r *web.Request, filter string) (*pagination.Paginator[models.Publication], error) {
	q, err := scoped(r, filter)
	if err != nil {
		return nil, err
	}
	list, err := q.OrderByDesc("availability_date").OrderByDesc("id").Paginate(r, r.Page(perPage))
	if err != nil {
		return nil, err
	}

	return list.Appends(map[string][]string{"status": {filter}}), nil
}

func filterCounts(r *web.Request) ([]pages.PublicationFilterCount, error) {
	counts := make([]pages.PublicationFilterCount, 0, len(filterKeys))
	for _, key := range filterKeys {
		q, err := scoped(r, key)
		if err != nil {
			return nil, err
		}
		n, err := q.Count(r)
		if err != nil {
			return nil, err
		}
		counts = append(counts, pages.PublicationFilterCount{Key: key, Count: n})
	}

	return counts, nil
}

// scoped is the firm's publications on visible cases (or none yet), then the
// inbox filter.
func scoped(ctx context.Context, filter string) (*model.Builder[models.Publication], error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(ctx)
	q := model.Query[models.Publication]().WhereEq("firm_id", viewer.FirmID).
		WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+visible+"))", args...)

	return narrow(q, filter), nil
}

func narrow(q *model.Builder[models.Publication], filter string) *model.Builder[models.Publication] {
	switch filter {
	case "pending":
		return q.WhereIn("status", pending())
	case "new":
		return q.WhereIn("status", pending()).WhereNull("seen_at")
	case "matched", "unmatched", "dismissed", "processed":
		return q.WhereEq("status", filter)
	}

	return q
}

func pending() []string { return models.PublicationPending }

// rowsOf builds the page's rows in order, naming cases and suggested members.
func rowsOf(ctx context.Context, items []models.Publication, cases []legalcase.CaseOption) ([]pages.PublicationRow, error) {
	names, err := memberNames(ctx, items)
	if err != nil {
		return nil, err
	}
	titles := make(map[int64]string, len(cases))
	for _, c := range cases {
		titles[c.ID] = c.Title
	}
	rows := make([]pages.PublicationRow, 0, len(items))
	for i := range items {
		rows = append(rows, rowOf(&items[i], titles, names))
	}

	return rows, nil
}

func rowOf(p *models.Publication, titles, names map[int64]string) pages.PublicationRow {
	row := pages.PublicationRow{
		ID: p.ID, Tribunal: p.Tribunal, CourtUnit: p.CourtUnit, CaseNumber: pubs.RealCaseNumber(p), CommunicationType: p.CommunicationType,
		AvailabilityDate: p.AvailabilityDate, PublicationDate: p.PublicationDate, Status: p.Status, MatchReason: p.MatchReason,
		LegalCaseID: p.LegalCaseID, Cancelled: p.IsCancelled(), IsNew: p.SeenAt == nil && p.IsPending(),
	}
	if title, ok := titles[valueOf(p.LegalCaseID)]; ok && p.LegalCaseID != nil {
		row.CaseTitle = &title
	}
	if name, ok := names[valueOf(p.SuggestedUserID)]; ok && p.SuggestedUserID != nil {
		row.SuggestedUserName = &name
	}

	return row
}

func valueOf(id *int64) int64 {
	if id == nil {
		return 0
	}

	return *id
}

// rowAt maps the page's publications to rows in order.
func rowAt(rows []pages.PublicationRow) func(models.Publication) pages.PublicationRow {
	next := 0

	return func(models.Publication) pages.PublicationRow {
		row := rows[next]
		next++

		return row
	}
}

func memberNames(ctx context.Context, items []models.Publication) (map[int64]string, error) {
	ids := make([]int64, 0, len(items))
	for _, p := range items {
		if p.SuggestedUserID != nil {
			ids = append(ids, *p.SuggestedUserID)
		}
	}
	names := map[int64]string{}
	if len(ids) == 0 {
		return names, nil
	}
	users, err := model.Query[models.User]().WhereIn("id", ids).Get(ctx)
	for _, u := range users {
		names[u.ID] = u.Name
	}

	return names, err
}
