package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/portal"
)

func registerPublicPortalRoutes(route *routing.Router) {
	route.Get("/portal/entrar", portal.ShowLogin)
	route.Post("/portal/entrar", portal.RequestLogin)
	route.Get("/portal/codigo", portal.ShowCode)
	route.Post("/portal/codigo", portal.VerifyCode)
	route.Get("/portal/magic", portal.VerifyMagic)
	route.Get("/portal/privacidade", portal.Privacy)

	route.Middleware(portal.Authenticate{}).Group(func(route *routing.Router) {
		route.Get("/portal", portal.Index)
		route.Get("/portal/processos/{id}", portal.ShowCase)
		route.Post("/portal/solicitacoes/{id}/upload", portal.UploadDocument)
		route.Post("/portal/sair", portal.Logout)
		route.Post("/portal/sair-de-todos", portal.LogoutEverywhere)
	})
}

func registerErpPortalRoutes(route *routing.Router) {
	route.Post("/erp/crm/contacts/{id}/portal/convite", portal.InviteContact)
	route.Post("/erp/crm/contacts/{id}/portal/suspender", portal.SuspendContact)
	route.Post("/erp/crm/contacts/{id}/portal/revogar", portal.RevokeContact)
	route.Put("/erp/juridico/cases/{id}/portal", portal.UpdateCasePortal)
	route.Put("/erp/juridico/cases/{case_id}/publicacoes/{pub_id}/portal", portal.UpdatePublicationPortal)
	route.Put("/erp/juridico/cases/{case_id}/prazos/{deadline_id}/portal", portal.UpdateDeadlinePortal)
	route.Put("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal", portal.UpdateRequirementPortal)
}
