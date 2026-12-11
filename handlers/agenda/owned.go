package agenda

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// findOwned loads the record named by the route's {id} and authorizes
// changing it. The member needs `agenda.manage` first (403, before any data is
// read); the lookup is limited to the member's firm, so another firm's record
// is a 404 like a missing ID; and the record's own policy then answers 404 for
// a task or appointment linked to a case the member may not see.
func findOwned[T any](r *web.Request, own func(*T) auth.Ability[models.User]) (T, error) {
	var none T
	if err := auth.Authorize(r, policies.ManageAgenda()); err != nil {
		return none, err
	}
	row, err := model.Query[T]().Scope(tenancy.InCurrentFirm[T](r)).FromRoute(r, "id")
	if err != nil {
		return none, err
	}

	return row, auth.Authorize(r, own(&row))
}
