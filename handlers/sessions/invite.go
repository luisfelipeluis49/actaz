package sessions

import (
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StartInFirm signs the user in to one firm: the invite flow lands the person
// in the firm they just joined. It answers with a redirect to the ERP.
func StartInFirm(r *web.Request, user *models.User, firmID int64, status string) *web.Response {
	member, err := tenancy.Resolve(r, user.ID, firmID)
	if err != nil {
		return web.Fail(err)
	}
	if member == nil {
		return web.Invalid("email", msgNoMember)
	}

	return start(r, user, member, false).With("status", status)
}

// SignInAfterInvite is StartInFirm for a person who proved the password: a
// second factor, when enabled, is still required before the session starts.
func SignInAfterInvite(r *web.Request, user *models.User, firmID int64, status string) *web.Response {
	if enabled, err := twoFactorEnabled(r, user.ID); err != nil || enabled {
		return twoFactorOrFail(err)
	}

	return StartInFirm(r, user, firmID, status)
}
