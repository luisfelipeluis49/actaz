// Package pages holds the typed Inertia pages and the one way to render them.
package pages

import (
	"strings"

	"go.laravel.com/inertia"
	"go.laravel.com/web"
)

// SiteComponentPrefix marks the public website, the only part that may be
// server-rendered (AGENTS.md "Rendering Mode").
const SiteComponentPrefix = "Site/"

// Render renders page. With INERTIA_SSR=true only Site/* pages are rendered on
// the server; ERP, ADM and auth pages are client-rendered, the Go equivalent
// of Rust's .without_ssr().
func Render(r *web.Request, page inertia.Page) *web.Response {
	if !strings.HasPrefix(page.Component(), SiteComponentPrefix) {
		inertia.WithoutSSR(r)
	}

	return inertia.RenderPage(page)
}
