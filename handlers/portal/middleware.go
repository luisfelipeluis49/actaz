// Package portal serves the client-portal authentication, case view,
// document upload, and ERP portal-curation handlers (#62, ADR 0058).
package portal

import (
	"context"
	"net/http"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type clientCtxKey struct{}

// Authenticate enforces a valid client-portal session cookie for the resolved firm.
type Authenticate struct{}

// Handle validates the portal session cookie or redirects to /portal/entrar.
func (Authenticate) Handle(r *web.Request, next web.Next) *web.Response {
	firm, err := tenancy.PublicFirm(r)
	if err != nil || firm == nil {
		return web.Abort(http.StatusNotFound)
	}
	raw := r.CookieValue(portal.CookieName)
	client, err := portal.AuthenticateSession(r, *firm, raw)
	if err != nil {
		return web.Fail(err)
	}
	if client == nil {
		return web.Redirect("/portal/entrar").WithCookie(clearSessionCookie(r))
	}
	return withPortalHeaders(next(r.WithContext(context.WithValue(r.Context(), clientCtxKey{}, client))))
}

func currentClient(r *web.Request) *portal.AuthenticatedClient {
	c, _ := r.Context().Value(clientCtxKey{}).(*portal.AuthenticatedClient)
	return c
}

func withPortalHeaders(res *web.Response) *web.Response {
	return res.WithHeader("Cache-Control", "private, no-store").
		WithHeader("X-Robots-Tag", "noindex, nofollow")
}
