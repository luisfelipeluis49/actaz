package members

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// InviteForm is the invitation of a new team member.
type InviteForm struct {
	Name                   string  `json:"name"`
	Email                  string  `json:"email"`
	ProfileID              int64   `json:"profile_id"`
	SupervisionKind        *string `json:"supervision_kind"`
	SupervisorMembershipID *int64  `json:"supervisor_membership_id"`
}

// Authorize sends guests to the login page; the handler checks the ability.
func (InviteForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires a name, an e-mail and an existing profile.
func (f *InviteForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Required, rule.Max(255)),
		rule.Field(&f.Email, rule.Required, rule.Email, rule.Max(255)),
		rule.Field(&f.ProfileID, rule.Required, rule.Exists("profiles", "id")),
	)
}

// Invite handles POST /adm/users/convites.
func Invite(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	form, err := r.Validate[InviteForm]()
	if err != nil {
		return web.Fail(err)
	}

	if _, _, err = userlifecycle.Invite(r, inviteParams(r, form)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Convite enviado com sucesso.")
}

func inviteParams(r *web.Request, form InviteForm) userlifecycle.InviteParams {
	return userlifecycle.InviteParams{
		Firm: tenancy.From(r).Firm, ActorUserID: models.CurrentUser(r).ID, Name: form.Name, Email: form.Email,
		ProfileID: form.ProfileID, SupervisionKind: form.SupervisionKind,
		SupervisorMembershipID: form.SupervisorMembershipID, BaseOrigin: r.Root(),
	}
}

// ResendInvite handles POST /adm/users/{member_id}/convite/reenviar.
func ResendInvite(r *web.Request) *web.Response {
	member, form, err := inviteTarget(r)
	if err != nil {
		return web.Fail(err)
	}

	_, err = userlifecycle.Resend(r, tenancy.From(r).Firm, models.CurrentUser(r).ID, member.ID, form.Revision, r.Root())
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Convite reenviado com sucesso.")
}

// CancelInvite handles DELETE /adm/users/{member_id}/convite.
func CancelInvite(r *web.Request) *web.Response {
	member, form, err := inviteTarget(r)
	if err != nil {
		return web.Fail(err)
	}

	if err := userlifecycle.Cancel(r, member.FirmID, models.CurrentUser(r).ID, member.ID, form.Revision); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Convite cancelado.")
}

// inviteTarget authorizes, finds the membership inside the firm and reads the revision.
func inviteTarget(r *web.Request) (models.FirmUser, Revision, error) {
	member, err := findMember(r)
	if err != nil {
		return member, Revision{}, err
	}

	form, err := r.Validate[Revision]()

	return member, form, err
}
