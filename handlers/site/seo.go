package site

import (
	"strings"

	fw "go.laravel.com/config"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// sitemapPaths is every plain page plus the privacy page, which has its own handler.
func sitemapPaths() []string {
	paths := make([]string, 0, len(Pages)+1)
	for _, spec := range Pages {
		paths = append(paths, spec.Path)
	}

	return append(paths, "/privacidade")
}

// Sitemap lists the canonical public pages and practice areas of the firm the
// host resolves to. Without a valid origin the urlset is empty.
func Sitemap(r *web.Request) *web.Response {
	origin, err := canonicalOrigin(r)
	if err != nil {
		return web.Fail(err)
	}

	body := `<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">` +
		sitemapEntries(origin) + "</urlset>"

	return web.Text(body).WithHeader("Content-Type", "application/xml; charset=utf-8")
}

func sitemapEntries(origin string) string {
	var urls strings.Builder
	if origin == "" {
		return ""
	}

	for _, path := range sitemapPaths() {
		urls.WriteString("<url><loc>" + origin + path + "</loc></url>")
	}

	for _, area := range practiceareas.All {
		urls.WriteString("<url><loc>" + origin + "/atuacao/" + area.Slug + "</loc></url>")
	}

	return urls.String()
}

// Robots keeps crawlers out of the private areas and points to the sitemap.
func Robots(r *web.Request) *web.Response {
	origin, err := canonicalOrigin(r)
	if err != nil {
		return web.Fail(err)
	}

	body := "User-agent: *\nAllow: /\nDisallow: /login\nDisallow: /erp\nDisallow: /adm\n"
	if origin != "" {
		body += "Sitemap: " + origin + "/sitemap.xml\n"
	}

	return web.Text(body).WithHeader("Content-Type", "text/plain; charset=utf-8")
}

// canonicalOrigin is the scheme and host the firm's pages are canonical under.
func canonicalOrigin(r *web.Request) (string, error) {
	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return "", err
	}

	url := pages.NewSiteSEO(firm, fw.From(r).App.URL, "").CanonicalURL

	return strings.TrimSuffix(url, "/"), nil
}
