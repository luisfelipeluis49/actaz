// Package sessions serves the login page, the login and the logout.
package sessions

import (
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
)

// Login is the login form. Anyone may submit it.
type Login struct {
	Email    string `json:"email" transform:"lowercase"`
	Password string `json:"password"`
	Remember bool   `json:"remember"`
}

// Authorize lets guests in; the route's RedirectIfAuthenticated turns signed-in users away.
func (Login) Authorize(*web.Request) error { return nil }

// Rules requires both fields.
func (f *Login) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Email, rule.Required, rule.Email),
		rule.Field(&f.Password, rule.Required),
	)
}

// Create renders Auth/Login.
func Create(r *web.Request) *web.Response {
	return pages.Render(r, pages.Login{})
}
