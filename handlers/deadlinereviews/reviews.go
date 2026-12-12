// Package deadlinereviews accepts or dismisses the new fatal date a calendar
// change proposes (#25). A fatal date never changes silently.
package deadlinereviews

import (
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const deadlinesPath = "/erp/juridico/prazos"

// resolvable loads the firm's review of the route and checks the member may
// resolve it; another firm's review is a 404.
func resolvable(r *web.Request) (models.DeadlineReview, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.DeadlineReview{}, err
	}
	review, err := deadlinecalc.FindReview(r, tenancy.FirmID(r), id)
	if errors.Is(err, sql.ErrNoRows) {
		return review, auth.DenyAsNotFound()
	}
	if err != nil {
		return review, err
	}

	return review, auth.Authorize(r, policies.ResolveReview(&review))
}

// Accept applies the recalculated fatal date to the deadline.
func Accept(r *web.Request) *web.Response {
	review, err := resolvable(r)
	if err == nil {
		err = deadlinecalc.Accept(r, &review, models.CurrentUser(r).ID)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(deadlinesPath).With("status", "Novo prazo fatal aplicado.")
}

// Dismiss keeps the stored dates.
func Dismiss(r *web.Request) *web.Response {
	review, err := resolvable(r)
	if err == nil {
		err = deadlinecalc.Dismiss(r, &review, models.CurrentUser(r).ID)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(deadlinesPath).With("status", "Revisão descartada; o prazo foi mantido.")
}
