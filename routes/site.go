package routes

import (
	"go.laravel.com/auth"
	"go.laravel.com/middleware"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/site"
	"github.com/luisfelipeluis49/actaz/handlers/siteidentity"
	"github.com/luisfelipeluis49/actaz/handlers/siteintake"
	"github.com/luisfelipeluis49/actaz/handlers/sitetheme"
)

// registerSiteRoutes registers the SITE module: the public website, its
// intake forms and the identity and theme administration (issue #258, W1).
func registerSiteRoutes(route *routing.Router) {
	publicSite(route)
	publicIntake(route)

	route.Middleware(auth.Authenticate{}).Group(func(route *routing.Router) {
		siteAdmin(route)
	})
}

func publicSite(route *routing.Router) {
	route.Get("/", site.Page("Site/Home", "/", "Home")).Name("home")
	route.Get("/escritorio", site.Page("Site/Office", "/escritorio", "Escritório"))
	route.Get("/atuacao", site.Page("Site/PracticeAreas", "/atuacao", "Áreas de Atuação"))
	route.Get("/atuacao/{slug}", site.PracticeArea)
	route.Get("/agendamento", site.Page("Site/Booking", "/agendamento", "Agendamento"))
	route.Get("/clientes", site.Page("Site/Clients", "/clientes", "Clientes"))
	route.Get("/contato", site.Page("Site/Contact", "/contato", "Contato"))
	route.Get("/privacidade", site.Privacy)
	route.Get("/site-assets/logo", site.Logo)
	route.Get("/site-assets/favicon", site.Favicon)
	route.Get("/sitemap.xml", site.Sitemap)
	route.Get("/robots.txt", site.Robots)
}

// publicIntake closes every submission while the firm has not published its
// identity (403) before the throttle counts the request, so a refusal never
// shows a rate-limit header.
func publicIntake(route *routing.Router) {
	route.Middleware(siteintake.Gate{}).Group(func(route *routing.Router) {
		route.Post("/contato", siteintake.Contact).Middleware(middleware.ThrottlePerMinute(5).WithBucket("site-contact"))
		route.Post("/agendamento", siteintake.Booking).Middleware(middleware.ThrottlePerMinute(5).WithBucket("site-booking"))
		route.Post("/chatbot/leads", siteintake.ChatbotLead).Middleware(middleware.ThrottlePerMinute(5).WithBucket("site-chatbot-lead"))
		route.Post("/chatbot/messages", siteintake.ChatbotMessage).Middleware(middleware.ThrottlePerMinute(20).WithBucket("site-chatbot"))
	})
}

func siteAdmin(route *routing.Router) {
	route.Get("/adm/site-identity", siteidentity.Show)
	route.Patch("/adm/site-identity/{firm_id}", siteidentity.Update)
	route.Post("/adm/site-identity/{firm_id}/website-assistant", siteidentity.WebsiteAssistant)
	route.Put("/adm/site-identity/{firm_id}/theme", sitetheme.Update)
	route.Post("/adm/site-identity/{firm_id}/theme/reset", sitetheme.Reset)
	route.Get("/adm/site-identity/{firm_id}/theme/logo", sitetheme.ShowLogo)
	route.Get("/adm/site-identity/{firm_id}/theme/favicon", sitetheme.ShowFavicon)
	route.Post("/adm/site-identity/{firm_id}/theme/logo", sitetheme.UploadLogo).Limits(web.Limits{Uploads: 3 << 20})
	route.Post("/adm/site-identity/{firm_id}/theme/favicon", sitetheme.UploadFavicon).Limits(web.Limits{Uploads: 1 << 20})
}
