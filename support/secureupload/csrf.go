// Package secureupload provides CSRF validation for file-upload routes before
// the framework parses multipart bodies into temporary files.
package secureupload

import (
	"crypto/subtle"
	"errors"

	"go.laravel.com/cookie"
	"go.laravel.com/crypt"
	fwmiddleware "go.laravel.com/middleware"
	"go.laravel.com/web"
)

// CSRF checks origin headers or a header CSRF token before calling next so a
// rejected upload never reaches multipart parsing or temporary-file staging.
type CSRF struct{}

// Handle enforces CSRF on state-changing requests without reading the body.
func (CSRF) Handle(r *web.Request, next web.Next) *web.Response {
	if !r.HasSession() {
		return web.Fail(errors.New("secureupload: CSRF needs a session"))
	}
	if sameOrigin(r) || validHeaderToken(r) {
		return next(r)
	}

	return web.Fail(fwmiddleware.ErrCSRFTokenMismatch)
}

func sameOrigin(r *web.Request) bool {
	if r.Header.Get("Sec-Fetch-Site") == "same-origin" {
		return true
	}
	origin := r.Header.Get("Origin")

	return origin != "" && origin == r.Root()
}

func validHeaderToken(r *web.Request) bool {
	sessionToken := r.Session().Token()
	if sessionToken == "" {
		return false
	}
	if token := headerToken(r); token != "" {
		return subtle.ConstantTimeCompare([]byte(token), []byte(sessionToken)) == 1
	}

	return false
}

func headerToken(r *web.Request) string {
	if token := r.Header.Get("X-CSRF-TOKEN"); token != "" {
		return token
	}
	xsrf := r.Header.Get("X-XSRF-TOKEN")
	if xsrf == "" {
		return ""
	}
	encrypter, err := crypt.From(r)
	if err != nil {
		return xsrf
	}
	value, _ := cookie.Decrypt(encrypter, "XSRF-TOKEN", xsrf)

	return value
}
