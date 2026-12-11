// Package siteintake serves the public intake forms of the website and the
// assistant chat. Every route here passes the Gate first.
package siteintake

import (
	"context"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/siteintake"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type firmKey struct{}

// Gate closes intake until the firm that owns the host has published its
// public identification (CED arts. 39, 44 and 46, Prov. 205/2021): no firm is
// a 404, an incomplete identity a 403, and nothing is processed in either case.
type Gate struct{}

// Handle resolves the firm once and hands it to the handler.
func (Gate) Handle(r *web.Request, next web.Next) *web.Response {
	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	if firm == nil {
		return web.Abort(404)
	}

	if !firm.SiteIdentity().Published() {
		return web.Abortf(403, "%s", siteintake.MsgUnavailable)
	}

	return next(r.WithContext(context.WithValue(r.Context(), firmKey{}, firm)))
}

// intakeFirm is the firm the Gate resolved.
func intakeFirm(r *web.Request) *models.Firm {
	firm, _ := r.Context().Value(firmKey{}).(*models.Firm)

	return firm
}
