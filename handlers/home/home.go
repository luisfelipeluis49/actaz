// Package home serves the public website's landing page.
package home

import (
	"go.laravel.com/config"
	"go.laravel.com/head"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
)

// Show renders Site/Home. The firm resolves from the host once tenancy lands
// (F3), so for now the page carries the default firm's identity.
func Show(r *web.Request) *web.Response {
	seo := pages.NewSiteSEO(pages.DefaultFirmName, config.From(r).App.URL, "/")
	head.Merge(r, head.Head{Title: "Home | " + pages.DefaultShortName, TitleTemplate: "%s"})

	return pages.Render(r, pages.Home{SEO: seo})
}
