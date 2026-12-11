// Package crmcontacts serves the CRM contact list, its CSV export and the
// staff triage form.
package crmcontacts

import (
	"net/url"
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
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const perPage = 25

// Filters are the list's query string.
type Filters struct {
	Q      string `json:"q"`
	Type   string `json:"type"`
	Status string `json:"status"`
	Source string `json:"source"`
}

// Rules bounds every filter.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Q, rule.Max(120)),
		rule.Field(&f.Type, rule.In("lead", "client")),
		rule.Field(&f.Status, rule.Max(64)),
		rule.Field(&f.Source, rule.Max(64)),
	)
}

// Index renders Erp/Crm/Contacts: the firm's contacts, newest first, 25 a page.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}

	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}

	rows, err := filtered(r, filters).OrderByDesc("created_at").OrderByDesc("id").Paginate(r, r.Page(perPage))
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, listPage(r, filters, rows))
}

func listPage(r *web.Request, filters Filters, rows *pagination.Paginator[models.Contact]) pages.Contacts {
	return pages.Contacts{
		Firm:      *tenancy.CurrentFirm(r),
		Contacts:  rows.Appends(query(filters)).Map(listRow),
		Filters:   pages.ContactFilters(filters),
		CanCreate: tenancy.Can(r, policies.PermissionManageContacts),
	}
}

// filtered scopes to the firm and applies the filters; the search matches name,
// email or phone, case-insensitively.
func filtered(r *web.Request, f Filters) *model.Builder[models.Contact] {
	q := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r))
	if term := trim(f.Q); term != "" {
		like := "%" + escapeLike(term) + "%"
		q = q.WhereGroup(func(g *model.Builder[models.Contact]) *model.Builder[models.Contact] {
			return g.WhereRaw(`name ILIKE ? ESCAPE '\'`, like).OrWhereRaw(`email ILIKE ? ESCAPE '\'`, like).OrWhereRaw(`phone ILIKE ? ESCAPE '\'`, like)
		})
	}

	for column, value := range map[string]string{"contact_type": f.Type, "status": f.Status, "source": f.Source} {
		if value != "" {
			q = q.WhereEq(column, value)
		}
	}

	return q
}

func query(f Filters) url.Values {
	return url.Values{"q": {f.Q}, "type": {f.Type}, "status": {f.Status}, "source": {f.Source}}
}

func listRow(c models.Contact) pages.ContactRow {
	return pages.ContactRow{ID: c.ID, Name: c.Name, Email: c.Email, Phone: c.Phone, ContactType: string(c.ContactType), Status: string(c.Status), Source: string(c.Source)}
}

func trim(text string) string { return strings.TrimSpace(text) }

// escapeLike makes %, _ and \ literal in an ILIKE pattern.
func escapeLike(term string) string {
	return strings.NewReplacer(`\`, `\\`, `%`, `\%`, `_`, `\_`).Replace(term)
}
