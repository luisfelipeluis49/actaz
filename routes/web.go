// Package routes registers the application's route files.
package routes

import (
	"net/http"

	"go.laravel.com/auth"
	fw "go.laravel.com/config"
	"go.laravel.com/middleware"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/dashboard"
	"github.com/luisfelipeluis49/actaz/handlers/disposal"
	"github.com/luisfelipeluis49/actaz/handlers/members"
	"github.com/luisfelipeluis49/actaz/handlers/sessions"
	"github.com/luisfelipeluis49/actaz/handlers/webhooks"
)

// Web registers the browser routes. The health route (/up) is registered by
// the framework from bootstrap.Options.
func Web(route *routing.Router, _ *fw.Config) {
	registerSiteRoutes(route)
	registerPublicPortalRoutes(route)
	route.Post("/webhooks/assinaturas/zapsign", webhooks.ZapSign).
		Middleware(middleware.ThrottlePerMinute(120).WithBucket("signature-webhook"))

	guests(route)
	staff(route)

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}

// guests holds the pages only signed-out visitors see.
func guests(route *routing.Router) {
	route.Middleware(auth.RedirectIfAuthenticated{}).Group(func(route *routing.Router) {
		route.Get("/login", sessions.Create).Name("login")
		route.Post("/login", sessions.Store)
	})
}

// staff holds the routes behind the login. The active-membership check runs
// for every web route (bootstrap/middleware.go).
func staff(route *routing.Router) {
	route.Middleware(auth.Authenticate{}).Group(func(route *routing.Router) {
		route.Post("/logout", sessions.Destroy)
		registerLawRoutes(route)
		route.Get("/erp", dashboard.Show).Name("dashboard")
		registerMemberRoutes(route)
		registerCrmRoutes(route)
		registerErpPortalRoutes(route)
		registerAgendaRoutes(route)
		registerFinanceRoutes(route)
	})
}

func registerMemberRoutes(route *routing.Router) {
	{
		route.Post("/adm/users/{member_id}/suspender", members.Pause)
		route.Post("/adm/users/{member_id}/reativar", members.Resume)
		route.Patch("/adm/users/{member_id}", members.UpdateProfile)
		route.Patch("/adm/lead-distribution", members.UpdateDistribution)
		route.Patch("/adm/users/{member_id}/practice-areas", members.UpdatePracticeAreas)
		route.Get("/adm/eliminacao-documentos", disposal.Index)
		route.Post("/adm/eliminacao-documentos/politicas", disposal.UpdatePolicy)
		route.Post("/adm/eliminacao-documentos/solicitar", disposal.StoreRequest)
		route.Post("/adm/eliminacao-documentos/{id}/aprovar", disposal.Approve)
		route.Post("/adm/eliminacao-documentos/{id}/rejeitar", disposal.Reject)
	}
}
