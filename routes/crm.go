package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/crmcapture"
	"github.com/luisfelipeluis49/actaz/handlers/crmchecklists"
	"github.com/luisfelipeluis49/actaz/handlers/crmconflicts"
	"github.com/luisfelipeluis49/actaz/handlers/crmcontacts"
	"github.com/luisfelipeluis49/actaz/handlers/crmfollowups"
	"github.com/luisfelipeluis49/actaz/handlers/crmfunnel"
	"github.com/luisfelipeluis49/actaz/handlers/crmproposals"
	"github.com/luisfelipeluis49/actaz/handlers/crmreports"
)

// registerCrmRoutes holds the CRM routes behind the login. It is the only CRM
// entry point in this package, so parallel module ports do not collide.
func registerCrmRoutes(route *routing.Router) {
	registerCrmContactRoutes(route)
	registerCrmFunnelRoutes(route)
	registerCrmFollowUpRoutes(route)
	registerCrmConflictRoutes(route)
	registerCrmChecklistRoutes(route)
	registerCrmProposalRoutes(route)
	registerCrmCaptureRoutes(route)
}

func registerCrmCaptureRoutes(route *routing.Router) {
	route.Get("/erp/crm/captura", crmcapture.Index)
	route.Post("/erp/crm/captura/{id}/atribuir", crmcapture.Assign)
	route.Post("/erp/crm/captura/{id}/status", crmcapture.UpdateStatus)
}

func registerCrmContactRoutes(route *routing.Router) {
	route.Get("/erp/crm/contacts", crmcontacts.Index)
	route.Get("/erp/crm/clientes", crmcontacts.Index)
	route.Get("/erp/crm/contacts.csv", crmcontacts.Export)
	route.Get("/erp/crm/triagem", crmcontacts.Create)
	route.Post("/erp/crm/contacts", crmcontacts.Store)
	route.Get("/erp/crm/contacts/{id}", crmcontacts.Show)
	route.Patch("/erp/crm/oportunidades/{id}/triagem", crmcontacts.UpdateTriage)
	route.Get("/erp/crm/contatos/{id}/destinos", crmcontacts.MergeTargets)
	route.Post("/erp/crm/contatos/{id}/mesclar", crmcontacts.Merge)
	route.Post("/erp/crm/contatos/{id}/eliminacao", crmcontacts.Erase)
	route.Get("/erp/crm/registros-de-conflito", crmcontacts.ConflictRecords)
	route.Get("/erp/crm/registros-de-conflito/{id}", crmcontacts.ShowConflictRecord)
	route.Post("/erp/crm/contacts/{id}/interactions", crmcontacts.StoreInteraction)
	route.Delete("/erp/crm/contacts/{id}/consents/{purpose}", crmcontacts.RevokeConsent)
}

func registerCrmFollowUpRoutes(route *routing.Router) {
	route.Get("/erp/crm/follow-ups", crmfollowups.Index)
	route.Post("/erp/crm/follow-ups/{id}/completion", crmfollowups.Complete)
	route.Post("/erp/crm/follow-ups/{id}/cancellation", crmfollowups.Cancel)
	route.Get("/erp/crm/relatorios", crmreports.Index)
}

func registerCrmConflictRoutes(route *routing.Router) {
	route.Get("/erp/crm/funil/oportunidades/{id}/partes-contrarias", crmconflicts.Index)
	route.Post("/erp/crm/funil/oportunidades/{id}/partes-contrarias", crmconflicts.Store)
	route.Delete("/erp/crm/funil/oportunidades/{id}/partes-contrarias/{party_id}", crmconflicts.Destroy)
	route.Post("/erp/crm/funil/oportunidades/{id}/verificacoes-de-conflito", crmconflicts.Check)
	route.Post("/erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito", crmconflicts.Clear)
}

func registerCrmFunnelRoutes(route *routing.Router) {
	route.Get("/erp/crm/funil", crmfunnel.Index)
	route.Patch("/erp/crm/funil/oportunidades/{id}/etapa", crmfunnel.Move)
	route.Patch("/erp/crm/funil/oportunidades/{id}", crmfunnel.Update)
	route.Put("/erp/crm/oportunidades/{id}/assistente", crmfunnel.SetAssistant)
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

func registerCrmProposalRoutes(route *routing.Router) {
	const base = "/erp/crm/oportunidades/{opportunity}/propostas"
	const version = base + "/{version}"
	route.Get(base, crmproposals.Index)
	route.Post(base, crmproposals.Store)
	route.Post(base+"/calculo", crmproposals.Calculate)
	route.Get(version, crmproposals.Show)
	route.Patch(version, crmproposals.Update)
	route.Post(version+"/enviar", crmproposals.Send)
	route.Post(version+"/revisar", crmproposals.Revise)
	route.Post(version+"/aceitar", crmproposals.Accept)
	route.Post(version+"/recusar", crmproposals.Reject)
	route.Get(version+"/imprimir", crmproposals.Print)
	registerCrmProposalSettingsRoutes(route)
}

func registerCrmProposalSettingsRoutes(route *routing.Router) {
	route.Get("/erp/crm/propostas/modelos", crmproposals.Templates)
	route.Post("/erp/crm/propostas/modelos", crmproposals.CreateTemplate)
	route.Patch("/erp/crm/propostas/modelos/{id}", crmproposals.UpdateTemplate)
	route.Delete("/erp/crm/propostas/modelos/{id}", crmproposals.DeleteTemplate)
	route.Get("/erp/crm/propostas/tabela-seccional", crmproposals.Minimums)
	route.Post("/erp/crm/propostas/tabela-seccional", crmproposals.CreateMinimum)
	route.Patch("/erp/crm/propostas/tabela-seccional/{id}", crmproposals.UpdateMinimum)
	route.Delete("/erp/crm/propostas/tabela-seccional/{id}", crmproposals.DeleteMinimum)
	route.Patch("/erp/crm/propostas/uf-padrao", crmproposals.UpdateDefaultUF)
}
