package cases

import (
	"net/url"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/pagination"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const perPage = 20

// Filters are the list's query string.
type Filters struct {
	Q                 string  `json:"q"`
	Status            *string `json:"status"`
	CaseType          *string `json:"case_type"`
	PracticeArea      *string `json:"practice_area"`
	ResponsibleUserID *int64  `json:"responsible_user_id"`
}

// Rules bounds every filter.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Q, rule.Max(100)),
		rule.Field(&f.Status, rule.In(statuses...)),
		rule.Field(&f.CaseType, rule.In(caseTypes...)),
		rule.Field(&f.PracticeArea, rule.Max(64)),
	)
}

// Index renders Erp/Law/Cases/Index: the cases the member may see, last updated
// first, 20 a page.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCases()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := listPage(r, filters)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

func listPage(r *web.Request, filters Filters) (pages.Cases, error) {
	rows, err := visibleQuery(r, filters)
	if err != nil {
		return pages.Cases{}, err
	}
	cases, err := rowsOf(r, rows)
	if err != nil {
		return pages.Cases{}, err
	}
	members, err := firmMembers(r)

	return pages.Cases{
		Firm: *tenancy.CurrentFirm(r), Cases: cases, Filters: echo(r, filters), Members: members,
		PracticeAreas: areaOptions(), CanManage: tenancy.Can(r, policies.PermissionCasesManage),
	}, err
}

func echo(r *web.Request, f Filters) pages.CaseFilters {
	return pages.CaseFilters{
		Q: f.Q, Status: f.Status, CaseType: f.CaseType, PracticeArea: f.PracticeArea,
		ResponsibleUserID: f.ResponsibleUserID, Page: r.Page(perPage).Number,
	}
}

// visibleQuery pages the firm's cases that the member may see.
func visibleQuery(r *web.Request, f Filters) (*pagination.Paginator[models.LegalCase], error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(r)
	q := model.Query[models.LegalCase]().WhereEq("firm_id", viewer.FirmID).WhereRaw("id IN ("+visible+")", args...)
	q, err = searched(r, q, f.Q)
	if err != nil {
		return nil, err
	}
	rows, err := equalities(q, f).OrderByDesc("updated_at").OrderByDesc("id").Paginate(r, r.Page(perPage))
	if err != nil {
		return nil, err
	}

	return rows.Appends(query(f)), nil
}

func equalities(q *model.Builder[models.LegalCase], f Filters) *model.Builder[models.LegalCase] {
	if f.Status != nil {
		q = q.WhereEq("status", *f.Status)
	}
	if f.CaseType != nil {
		q = q.WhereEq("case_type", *f.CaseType)
	}
	if f.PracticeArea != nil {
		q = q.WhereEq("practice_area", *f.PracticeArea)
	}
	if f.ResponsibleUserID != nil {
		q = q.WhereEq("responsible_user_id", *f.ResponsibleUserID)
	}

	return q
}

func query(f Filters) url.Values {
	values := url.Values{"q": {f.Q}}
	set := func(key string, value *string) {
		if value != nil {
			values.Set(key, *value)
		}
	}
	set("status", f.Status)
	set("case_type", f.CaseType)
	set("practice_area", f.PracticeArea)
	if f.ResponsibleUserID != nil {
		values.Set("responsible_user_id", strconv.FormatInt(*f.ResponsibleUserID, 10))
	}

	return values
}

// searched matches the plain columns of unsealed cases, the client's name and,
// for a CNJ number, the number itself and its blind index: a sealed case's text
// is ciphertext and is found only through that index.
func searched(r *web.Request, q *model.Builder[models.LegalCase], term string) (*model.Builder[models.LegalCase], error) {
	term = strings.TrimSpace(term)
	if term == "" {
		return q, nil
	}
	like := "%" + escapeLike(term) + "%"
	number, index, err := numberIndex(r, term)
	if err != nil {
		return nil, err
	}

	return q.WhereGroup(func(g *model.Builder[models.LegalCase]) *model.Builder[models.LegalCase] {
		return byNumber(byText(g, tenancy.FirmID(r), like), number, index)
	}), nil
}

// byText matches the plain columns of unsealed cases and the client's name.
func byText(g *model.Builder[models.LegalCase], firmID int64, like string) *model.Builder[models.LegalCase] {
	return g.WhereRaw(`(is_sealed = false AND (title ILIKE ? ESCAPE '\' OR case_number ILIKE ? ESCAPE '\' OR subject ILIKE ? ESCAPE '\'))`, like, like, like).
		OrWhereRaw(`contact_id IN (SELECT id FROM contacts WHERE firm_id = ? AND name ILIKE ? ESCAPE '\')`, firmID, like)
}

// byNumber adds the exact CNJ number and its blind index, the only way to find a
// sealed case by its number.
func byNumber(g *model.Builder[models.LegalCase], number string, index *string) *model.Builder[models.LegalCase] {
	if index == nil {
		return g
	}

	return g.OrWhereRaw("case_number = ?", number).OrWhereRaw("case_number_index = ?", *index)
}

// numberIndex is the canonical number and blind index when the term is a CNJ
// number.
func numberIndex(r *web.Request, term string) (string, *string, error) {
	parsed, err := cnj.Parse(term)
	if err != nil {
		return "", nil, nil //nolint:nilerr // a term that is not a CNJ number is a plain text search
	}
	number := parsed.String()
	index, err := legalcase.CNJIndex(r, tenancy.FirmID(r), &number)

	return number, index, err
}

// escapeLike makes %, _ and \ literal in an ILIKE pattern.
func escapeLike(term string) string {
	return strings.NewReplacer(`\`, `\\`, `%`, `\%`, `_`, `\_`).Replace(term)
}

// rowsOf turns a page of cases into list rows with the client's and the
// responsible lawyer's names.
func rowsOf(r *web.Request, page *pagination.Paginator[models.LegalCase]) (*pagination.Paginator[pages.CaseRow], error) {
	items := page.Items()
	clients, err := contactNames(r, idsOf(items, func(c models.LegalCase) *int64 { return c.ContactID }))
	if err != nil {
		return nil, err
	}
	lawyers, err := userNames(r, idsOf(items, func(c models.LegalCase) *int64 { return c.ResponsibleUserID }))
	if err != nil {
		return nil, err
	}

	return page.Map(func(c models.LegalCase) pages.CaseRow { return rowOf(c, clients, lawyers) }), nil
}

func idsOf(cases []models.LegalCase, pick func(models.LegalCase) *int64) []int64 {
	ids := make([]int64, 0, len(cases))
	for _, c := range cases {
		if id := pick(c); id != nil {
			ids = append(ids, *id)
		}
	}

	return ids
}

func rowOf(c models.LegalCase, clients, lawyers map[int64]string) pages.CaseRow {
	text := legalcase.TextOf(&c)

	return pages.CaseRow{
		ID: c.ID, Title: text.Title, CaseType: c.CaseType, CaseNumber: text.CaseNumber, Subject: text.Subject,
		IsSealed: c.IsSealed, ConfidentialityLevel: c.EffectiveConfidentiality(), Status: c.Status,
		PracticeArea: c.PracticeArea, Court: c.Court, ClientName: nameOf(clients, c.ContactID),
		ResponsibleName: nameOf(lawyers, c.ResponsibleUserID), UpdatedAt: c.UpdatedAt,
	}
}

func nameOf(names map[int64]string, id *int64) *string {
	if id == nil {
		return nil
	}
	name, ok := names[*id]
	if !ok {
		return nil
	}

	return &name
}
