package invites

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/sessions"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/loginlock"
)

const (
	flashExisting = "Convite aceito! Novo escritório vinculado à sua conta."
	flashNew      = "Convite aceito! Bem-vindo ao escritório."
	msgBadInvite  = "Este convite é inválido ou já expirou."
	msgBadPass    = "Senha atual incorreta. Autentique-se com sua conta existente para aceitar o convite."
	msgMismatch   = "As credenciais informadas não correspondem à conta convidada."
)

func loadInvitee(r *web.Request, p *userlifecycle.Pending) (models.User, error) {
	return model.Query[models.User]().Find(r, p.UserID)
}

// Store handles POST /convites/{token}.
func Store(r *web.Request) *web.Response {
	token := r.PathValue("token")
	pending, err := userlifecycle.FindPending(r, token)
	if err != nil {
		return web.Fail(err)
	}
	if pending == nil {
		return web.Fail(httperr.Field("token", msgBadInvite))
	}

	return accept(r, token, pending)
}

func accept(r *web.Request, token string, pending *userlifecycle.Pending) *web.Response {
	invitee, err := loadInvitee(r, pending)
	if err != nil {
		return web.Fail(err)
	}

	existing, err := userlifecycle.IsExistingAccount(r, invitee)
	if err != nil {
		return web.Fail(err)
	}
	if existing {
		return acceptExisting(r, token, pending, invitee)
	}

	return acceptNew(r, token, pending)
}

func acceptNew(r *web.Request, token string, pending *userlifecycle.Pending) *web.Response {
	form, err := r.Validate[NewAccountForm]()
	if err != nil {
		return web.Fail(err)
	}

	user, err := userlifecycle.AcceptNew(r, token, form.Name, form.Password)
	if err != nil {
		return web.Fail(err)
	}

	return sessions.StartInFirm(r, &user, pending.FirmID, flashNew)
}

func acceptExisting(r *web.Request, token string, pending *userlifecycle.Pending, invitee models.User) *web.Response {
	if current := models.CurrentUser(r); current != nil && current.ID == invitee.ID {
		if err := userlifecycle.AcceptExisting(r, token, invitee.ID); err != nil {
			return web.Fail(err)
		}

		return sessions.StartInFirm(r, current, pending.FirmID, flashExisting)
	}

	return acceptWithPassword(r, token, pending, invitee)
}

// acceptWithPassword takes the same gate as the login form: the lockout, the
// failed-attempt accounting and the session set-up.
func acceptWithPassword(r *web.Request, token string, pending *userlifecycle.Pending, invitee models.User) *web.Response {
	form, err := r.Validate[ExistingAccountForm]()
	if err != nil {
		return web.Fail(err)
	}

	verified, refusal := passwordGate(r, invitee, form.CurrentPassword)
	if refusal != nil {
		return refusal
	}

	return finishWithPassword(r, token, pending, invitee, verified)
}

// passwordGate applies the lockout and checks the password; a non-nil response is the refusal.
func passwordGate(r *web.Request, invitee models.User, password string) (*models.User, *web.Response) {
	if err := loginlock.Slowdown(r, invitee.Email, loginlock.Wait); err != nil {
		return nil, web.Fail(err)
	}
	if locked, err := loginlock.Locked(r, invitee.Email, r.IP()); err != nil || locked {
		return nil, lockedOrFail(err)
	}

	verified, err := auth.Validate[models.User](r, invitee.Email, password)
	if err != nil {
		return nil, web.Fail(err)
	}
	if verified == nil {
		return nil, wrongPassword(r, invitee.Email)
	}

	return verified, nil
}

func finishWithPassword(r *web.Request, token string, pending *userlifecycle.Pending, invitee models.User, verified *models.User) *web.Response {
	if err := loginlock.Clear(r, invitee.Email, r.IP()); err != nil {
		return web.Fail(err)
	}
	if verified.ID != invitee.ID || verified.DeletedAt != nil {
		return web.Invalid("current_password", msgMismatch)
	}
	if err := userlifecycle.AcceptExisting(r, token, verified.ID); err != nil {
		return web.Fail(err)
	}

	return sessions.SignInAfterInvite(r, verified, pending.FirmID, flashExisting)
}

func lockedOrFail(err error) *web.Response {
	if err != nil {
		return web.Fail(err)
	}

	return web.Invalid("current_password", loginlock.Message)
}

func wrongPassword(r *web.Request, email string) *web.Response {
	locked, err := loginlock.Fail(r, email, r.IP())
	if err != nil {
		return web.Fail(err)
	}
	if locked {
		return web.Invalid("current_password", loginlock.Message)
	}

	return web.Invalid("current_password", msgBadPass)
}
