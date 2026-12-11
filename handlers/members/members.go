// Package members changes the lifecycle of a firm's team members (ADM users).
// Invites, removal and profile changes follow in later waves.
package members

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Suspend is the suspension form: the membership revision the page showed and
// the reason, which is kept with the membership.
type Suspend struct {
	Revision int64  `json:"revision"`
	Reason   string `json:"reason"`
}

// Authorize sends guests to the login page before the form is validated.
func (Suspend) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires both fields.
func (f *Suspend) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Revision, rule.Required),
		rule.Field(&f.Reason, rule.Required, rule.Max(500)),
	)
}

// Revision is the form that carries only the revision.
type Revision struct {
	Revision int64 `json:"revision"`
}

// Authorize sends guests to the login page before the form is validated.
func (Revision) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the revision.
func (f *Revision) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Revision, rule.Required))
}

// findMember loads the membership named by the route inside the current firm
// and authorizes managing it. A membership of another firm is a 404, the same
// answer as for an ID that does not exist.
func findMember(r *web.Request) (models.FirmUser, error) {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return models.FirmUser{}, err
	}

	member, err := model.Query[models.FirmUser]().
		Scope(tenancy.InCurrentFirm[models.FirmUser](r)).FromRoute(r, "member_id")
	if err != nil {
		return member, err
	}

	return member, auth.Authorize(r, policies.ManageMember(&member))
}
