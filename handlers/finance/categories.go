package finance

import (
	"regexp"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

var categoryCode = regexp.MustCompile(`^[a-z0-9_]+$`)

// CategoryInput validates POST /erp/financeiro/categorias.
type CategoryInput struct {
	Code   string `json:"code"`
	Name   string `json:"name"`
	Nature string `json:"nature"`
}

// Rules declares the field rules.
func (c *CategoryInput) Rules() validation.Rules {
	return validation.For(c,
		rule.Field(&c.Code, rule.Required, rule.Max(80)),
		rule.Field(&c.Name, rule.Required, rule.Max(100)),
	)
}

// CreateCategory handles POST /erp/financeiro/categorias.
func CreateCategory(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[CategoryInput]()
	if err != nil {
		return web.Fail(err)
	}
	if !slices.Contains(natures, in.Nature) || !categoryCode.MatchString(in.Code) {
		return web.Fail(httperr.Field("nature", "Selecione uma natureza e um código estável válido."))
	}
	if _, err := svc.CreateCategory(r, tenancy.FirmID(r), in.Code, strings.TrimSpace(in.Name), in.Nature, models.CurrentUser(r).ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

// UpdateCategoryInput validates PATCH /erp/financeiro/categorias/{id}.
type UpdateCategoryInput struct {
	Name   string `json:"name"`
	Active bool   `json:"active"`
	Nature string `json:"nature"`
}

// Rules declares the field rules.
func (c *UpdateCategoryInput) Rules() validation.Rules {
	return validation.For(c, rule.Field(&c.Name, rule.Required, rule.Max(100)))
}

// UpdateCategory handles PATCH /erp/financeiro/categorias/{id}.
func UpdateCategory(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	firmID := tenancy.FirmID(r)
	if err := ensureExists(r, firmID, "finance_categories", id); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[UpdateCategoryInput]()
	if err != nil {
		return web.Fail(err)
	}
	if !slices.Contains(natures, in.Nature) {
		return web.Fail(httperr.Field("nature", "Selecione uma natureza válida."))
	}
	if err := svc.UpdateCategory(r, firmID, id, strings.TrimSpace(in.Name), in.Active, in.Nature, models.CurrentUser(r).ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}
