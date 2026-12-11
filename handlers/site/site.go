// Package site serves the public institutional website: its pages, the
// sitemap and robots files, and the firm's public logo and favicon.
package site

import (
	"database/sql"
	"errors"
	"fmt"

	fw "go.laravel.com/config"
	"go.laravel.com/head"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// PageSpec declares a plain public page once: the route registers Path and the
// canonical URL and sitemap use the same value, so they cannot drift.
type PageSpec struct {
	Path      string
	Component string
	Title     string // shown before the firm's name
}

// Pages are the plain public pages, in sitemap order. /atuacao/{slug} and
// /privacidade have their own handlers and are added to the sitemap by name.
var Pages = []PageSpec{
	{Path: "/", Component: "Site/Home", Title: "Home"},
	{Path: "/escritorio", Component: "Site/Office", Title: "Escritório"},
	{Path: "/atuacao", Component: "Site/PracticeAreas", Title: "Áreas de Atuação"},
	{Path: "/agendamento", Component: "Site/Booking", Title: "Agendamento"},
	{Path: "/clientes", Component: "Site/Clients", Title: "Clientes"},
	{Path: "/contato", Component: "Site/Contact", Title: "Contato"},
}

// Page returns the handler of a plain public page.
func Page(spec PageSpec) func(*web.Request) *web.Response {
	component, path, title := spec.Component, spec.Path, spec.Title

	return func(r *web.Request) *web.Response {
		firm, err := tenancy.PublicFirm(r)
		if err != nil {
			return web.Fail(err)
		}

		page, err := build(r, firm, component, path, title)
		if err != nil {
			return web.Fail(err)
		}

		return pages.Render(r, page)
	}
}

// PracticeArea renders Site/PracticeArea for a known slug; an unknown slug is a
// 404 before anything else is read.
func PracticeArea(r *web.Request) *web.Response {
	area, found := practiceareas.Find(r.PathValue("slug"))
	if !found {
		return web.Abort(404)
	}

	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	base, err := build(r, firm, "Site/PracticeArea", "/atuacao/"+area.Slug, area.Title)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.PracticeAreaPage{SitePage: base, Slug: area.Slug, Title: area.Title})
}

// build gathers the props every public page shares and merges the page title.
func build(r *web.Request, firm *models.Firm, component, path, title string) (pages.SitePage, error) {
	theme, err := resolveTheme(r, firm)
	if err != nil {
		return pages.SitePage{}, err
	}

	name := pages.DefaultShortName
	if firm != nil {
		name = firm.Name
	}

	head.Merge(r, head.Head{Title: fmt.Sprintf("%s | %s", title, name), TitleTemplate: "%s"})
	seo := pages.NewSiteSEO(firm, fw.From(r).App.URL, path)

	return pages.NewSitePage(component, seo, publicIdentity(firm), theme), nil
}

// resolveTheme is the firm's theme, or the default for a firm without a row.
func resolveTheme(r *web.Request, firm *models.Firm) (sitetheme.Resolved, error) {
	if firm == nil {
		return sitetheme.Default(), nil
	}

	row, err := model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firm.ID).First(r)
	if isNoRows(err) {
		return sitetheme.Default(), nil
	}

	if err != nil {
		return sitetheme.Resolved{}, err
	}

	return sitetheme.FromModel(&row, true, firm.ID), nil
}

// publicIdentity is the responsible lawyer of a firm whose identity is complete.
func publicIdentity(firm *models.Firm) *pages.PublicIdentity {
	if firm == nil {
		return nil
	}

	identity, published := firm.PublishedSiteIdentity()
	if !published {
		return nil
	}

	registrations := make([]string, 0, len(identity.Registrations))
	for _, registration := range identity.Registrations {
		registrations = append(registrations, fmt.Sprintf("OAB/%s %s", registration.State, registration.Number))
	}

	return &pages.PublicIdentity{Name: *identity.ResponsibleName, Registrations: registrations}
}

func isNoRows(err error) bool { return errors.Is(err, sql.ErrNoRows) }
