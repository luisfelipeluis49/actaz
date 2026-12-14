package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/crmchecklists"
	"github.com/luisfelipeluis49/actaz/handlers/crmcontacts"
	"github.com/luisfelipeluis49/actaz/handlers/crmfunnel"
)

// registerCrmRoutes holds the CRM routes behind the login. It is the only CRM
// entry point in this package, so parallel module ports do not collide.
func registerCrmRoutes(route *routing.Router) {
	route.Get("/erp/crm/contacts", crmcontacts.Index)
	route.Get("/erp/crm/clientes", crmcontacts.Index)
	route.Get("/erp/crm/contacts.csv", crmcontacts.Export)
	route.Get("/erp/crm/triagem", crmcontacts.Create)
	route.Post("/erp/crm/contacts", crmcontacts.Store)
	route.Get("/erp/crm/contacts/{id}", crmcontacts.Show)
	route.Patch("/erp/crm/oportunidades/{id}/triagem", crmcontacts.UpdateTriage)
	route.Post("/erp/crm/contacts/{id}/interactions", crmcontacts.StoreInteraction)
	route.Delete("/erp/crm/contacts/{id}/consents/{purpose}", crmcontacts.RevokeConsent)

	registerCrmFunnelRoutes(route)
	registerCrmChecklistRoutes(route)
}

func registerCrmFunnelRoutes(route *routing.Router) {
	route.Get("/erp/crm/funil", crmfunnel.Index)
	route.Patch("/erp/crm/funil/oportunidades/{id}/etapa", crmfunnel.Move)
	route.Patch("/erp/crm/funil/oportunidades/{id}", crmfunnel.Update)
	route.Post("/erp/crm/contacts/{id}/opportunities", crmfunnel.Store)
	route.Post("/erp/crm/funil/etapas", crmfunnel.StoreStage)
	route.Patch("/erp/crm/funil/etapas/{id}", crmfunnel.UpdateStage)
	route.Patch("/erp/crm/funil/etapas/{id}/posicao", crmfunnel.ReorderStage)
	route.Delete("/erp/crm/funil/etapas/{id}", crmfunnel.DestroyStage)
}

func registerCrmChecklistRoutes(route *routing.Router) {
	route.Get("/erp/crm/checklist-templates", crmchecklists.Index)
	route.Post("/erp/crm/checklist-templates", crmchecklists.Store)
	route.Patch("/erp/crm/checklist-templates/{id}", crmchecklists.Update)
	route.Post("/erp/crm/opportunities/{opportunity_id}/checklists/{template_id}", crmchecklists.Apply)
	route.Patch("/erp/crm/checklist-items/{id}", crmchecklists.UpdateItem)
}
