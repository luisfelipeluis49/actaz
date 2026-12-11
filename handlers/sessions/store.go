package sessions

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/loginlock"
)

// Messages of the login form, as the Rust app words them.
const (
	msgCredentials = "Essas credenciais não correspondem aos nossos registros."
	msgRemoved     = "Sua conta está suspensa ou foi removida do escritório."
	msgNoMember    = "Sua conta está suspensa, removida ou aguardando aceite do convite."
	msgTwoFactor   = "A autenticação em duas etapas ainda não está disponível nesta versão. Procure o administrador do escritório."
)

// Store checks the credentials and signs the user in. A wrong password counts
// toward the (email, IP) lockout; five failures lock the pair for 15 minutes.
func Store(r *web.Request) *web.Response {
	form, err := r.Validate[Login]()
	if err != nil {
		return web.Fail(err)
	}

	if err := loginlock.Slowdown(r, form.Email, loginlock.Wait); err != nil {
		return web.Fail(err)
	}

	if locked, err := loginlock.Locked(r, form.Email, r.IP()); err != nil || locked {
		return lockedOrFail(err)
	}

	return verify(r, form)
}

// verify checks the password; a match clears the lock and signs in.
func verify(r *web.Request, form Login) *web.Response {
	user, err := auth.Validate[models.User](r, form.Email, form.Password)
	if err != nil {
		return web.Fail(err)
	}

	if user == nil {
		return failed(r, form.Email)
	}

	if err := loginlock.Clear(r, form.Email, r.IP()); err != nil {
		return web.Fail(err)
	}

	return signIn(r, user, form.Remember)
}

func lockedOrFail(err error) *web.Response {
	if err != nil {
		return web.Fail(err)
	}

	return web.Invalid("email", loginlock.Message)
}

// failed records the failure and answers with the lock or the credentials message.
func failed(r *web.Request, email string) *web.Response {
	locked, err := loginlock.Fail(r, email, r.IP())
	if err != nil {
		return web.Fail(err)
	}

	if locked {
		return web.Invalid("email", loginlock.Message)
	}

	return web.Invalid("email", msgCredentials)
}
