package members

import (
	"net/http"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// RelaxSodForm relaxes one segregation-of-duties rule with a justification.
type RelaxSodForm struct {
	RuleKey       string `json:"rule_key"`
	Justification string `json:"justification"`
}

// Authorize sends guests to the login page; the handler checks the ability.
func (RelaxSodForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires both fields.
func (f *RelaxSodForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.RuleKey, rule.Required, rule.Max(64)),
		rule.Field(&f.Justification, rule.Required, rule.Max(1000)),
	)
}

// RelaxSod handles POST /adm/users/sod-overrides.
func RelaxSod(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	form, err := r.Validate[RelaxSodForm]()
	if err != nil {
		return web.Fail(err)
	}

	if err := relax(r, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Regra de segregação de funções flexibilizada.")
}

func relax(r *web.Request, form RelaxSodForm) error {
	spec, found := sod.SpecByKey(form.RuleKey)
	if !found {
		return httperr.NotFound()
	}

	_, err := sod.RelaxRule(r, tenancy.FirmID(r), models.CurrentUser(r).ID, spec.Rule(), form.Justification)

	return err
}

// RestoreSod handles DELETE /adm/users/sod-overrides/{rule_key}.
func RestoreSod(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	spec, found := sod.SpecByKey(r.PathValue("rule_key"))
	if !found {
		return web.Fail(httperr.NotFound())
	}

	if err := sod.RestoreRule(r, tenancy.FirmID(r), models.CurrentUser(r).ID, spec.Rule()); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Regra de segregação de funções restaurada.")
}

// DeleteUsersChild routes DELETE /adm/users/{first}/{second}. The Go router
// refuses two patterns that can both match one path, and
// /adm/users/sod-overrides/{rule_key} overlaps /adm/users/{member_id}/convite,
// so one pattern takes both and hands over to the handler of its path.
func DeleteUsersChild(r *web.Request) *web.Response {
	first, second := r.PathValue("first"), r.PathValue("second")

	switch {
	case first == "sod-overrides":
		r.SetPathValue("rule_key", second)

		return RestoreSod(r)
	case second == "convite":
		r.SetPathValue("member_id", first)

		return CancelInvite(r)
	}

	return web.Abort(http.StatusNotFound)
}
