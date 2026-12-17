// Package invites serves the public pages that accept a team invitation.
package invites

import (
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
)

// NewAccountForm accepts the invitation of a brand-new account.
type NewAccountForm struct {
	Name                 *string `json:"name"`
	Password             string  `json:"password"`
	PasswordConfirmation string  `json:"password_confirmation"`
}

// Authorize lets anyone with the token in.
func (NewAccountForm) Authorize(*web.Request) error { return nil }

// Rules requires a confirmed password.
func (f *NewAccountForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Max(255)),
		rule.Field(&f.Password, rule.Required, rule.Password, rule.Confirmed),
	)
}

// ExistingAccountForm proves ownership of an existing account.
type ExistingAccountForm struct {
	CurrentPassword string `json:"current_password"`
}

// Authorize lets anyone with the token in.
func (ExistingAccountForm) Authorize(*web.Request) error { return nil }

// Rules requires the current password.
func (f *ExistingAccountForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.CurrentPassword, rule.Required))
}

// Show handles GET /convites/{token}. It never reveals more than the firm name
// and the masked e-mail of an open invitation.
func Show(r *web.Request) *web.Response {
	token := r.PathValue("token")
	page, err := showPage(r, token)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func showPage(r *web.Request, token string) (pages.AcceptInvite, error) {
	page := pages.AcceptInvite{Token: token}
	pending, err := userlifecycle.FindPending(r, token)
	if err != nil || pending == nil {
		return page, err
	}

	user, err := loadInvitee(r, pending)
	if err != nil {
		return page, err
	}
	firmName, err := db.SelectOne[string](r, `SELECT name FROM firms WHERE id = ?`, pending.FirmID)
	if err != nil {
		return page, err
	}

	return openInvitePage(r, page, user, firmName)
}

func openInvitePage(r *web.Request, page pages.AcceptInvite, user models.User, firmName string) (pages.AcceptInvite, error) {
	masked := userlifecycle.MaskEmail(user.Email)
	existing, err := userlifecycle.IsExistingAccount(r, user)
	current := models.CurrentUser(r)
	page.Valid, page.FirmName, page.MaskedEmail, page.IsExistingUser = true, &firmName, &masked, existing
	page.LoggedInAsInvitee = current != nil && current.ID == user.ID

	return page, err
}
