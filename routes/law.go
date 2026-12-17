package routes

import (
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/cadernoruns"
	"github.com/luisfelipeluis49/actaz/handlers/calculators"
	"github.com/luisfelipeluis49/actaz/handlers/calendar"
	"github.com/luisfelipeluis49/actaz/handlers/cases"
	"github.com/luisfelipeluis49/actaz/handlers/courtevents"
	"github.com/luisfelipeluis49/actaz/handlers/credentials"
	"github.com/luisfelipeluis49/actaz/handlers/deadlinereviews"
	"github.com/luisfelipeluis49/actaz/handlers/deadlines"
	"github.com/luisfelipeluis49/actaz/handlers/docreqs"
	"github.com/luisfelipeluis49/actaz/handlers/doctemplates"
	"github.com/luisfelipeluis49/actaz/handlers/domicilio"
	"github.com/luisfelipeluis49/actaz/handlers/jurimetrics"
	"github.com/luisfelipeluis49/actaz/handlers/obligations"
	"github.com/luisfelipeluis49/actaz/handlers/processmonitoring"
	"github.com/luisfelipeluis49/actaz/handlers/publicationreviews"
	"github.com/luisfelipeluis49/actaz/handlers/publications"
	"github.com/luisfelipeluis49/actaz/handlers/signatures"
	"github.com/luisfelipeluis49/actaz/handlers/stagnation"
	"github.com/luisfelipeluis49/actaz/handlers/vault"
	"github.com/luisfelipeluis49/actaz/support/secureupload"
)

// registerLawRoutes registers the law vertical's routes. It runs inside the
// authenticated group.
func registerLawRoutes(route *routing.Router) {
	registerCalculatorRoutes(route)
	registerVaultRoutes(route)
	registerDocumentVaultRoutes(route)
	registerCaseRoutes(route)
	registerDocumentRequirementRoutes(route)
	registerStagnationRoutes(route)
	registerCalendarRoutes(route)
	registerDeadlineRoutes(route)
	registerCourtEventRoutes(route)
	registerPublicationRoutes(route)
	registerPublicationReviewRoutes(route)
	registerDomicilioRoutes(route)
	registerProcessMonitoringRoutes(route)
	registerObligationRoutes(route)
	registerDocumentTemplateRoutes(route)
	registerSignatureRoutes(route)
	route.Get("/erp/juridico/jurimetria", jurimetrics.Index)
}

func registerCalculatorRoutes(route *routing.Router) {
	route.Get("/erp/juridico/calculadoras", calculators.Index)
	route.Post("/erp/juridico/calculadoras/correcao", calculators.Correction)
	route.Post("/erp/juridico/calculadoras/verbas-rescisorias", calculators.Severance)
	route.Post("/erp/juridico/calculadoras/honorarios", calculators.Fee)
	route.Post("/erp/juridico/calculadoras/parcelas", calculators.Installments)
}

func registerVaultRoutes(route *routing.Router) {
	route.Get("/erp/juridico/cofre", credentials.Index)
	route.Post("/erp/juridico/cofre", credentials.Store)
	route.Put("/erp/juridico/cofre/{id}", credentials.Update)
	route.Delete("/erp/juridico/cofre/{id}", credentials.Destroy)
	route.Post("/erp/juridico/cofre/{id}/revelacao", credentials.Reveal)
}

func registerDocumentVaultRoutes(route *routing.Router) {
	route.Get("/erp/juridico/documentos", vault.Index)
	route.Post("/erp/juridico/documentos", vault.Store).
		Limits(web.Limits{Uploads: 11 << 20}).
		Middleware(secureupload.CSRF{})
	route.Get("/erp/juridico/documentos/arquivos/{id}", vault.Download)
	route.Get("/erp/juridico/documentos/{id}/versoes/{version_id}", vault.DownloadVersion)
	route.Post("/erp/juridico/documentos/{id}/versoes", vault.StoreVersion).
		Limits(web.Limits{Uploads: 11 << 20}).
		Middleware(secureupload.CSRF{})
	route.Post("/erp/juridico/documentos/{id}/versoes/{version_id}/restaurar", vault.RestoreVersion)
	route.Post("/erp/juridico/documentos/{id}/ciclo", vault.TransitionLifecycle)
	route.Post("/erp/juridico/documentos/{id}/reabrir", vault.Reabrir)
	route.Post("/erp/juridico/documentos/{id}/verificar-integridade", vault.VerifyIntegrity)
	route.Post("/erp/juridico/documentos/{id}/bloqueio-legal", vault.ToggleLegalHold)
	route.Patch("/erp/juridico/documentos/{id}/confidencialidade", vault.UpdateConfidentiality)
	route.Delete("/erp/juridico/documentos/{id}", vault.Destroy)
}

func registerDocumentRequirementRoutes(route *routing.Router) {
	route.Post("/erp/juridico/processos/{case_id}/documentos-exigidos", docreqs.Store)
	route.Put("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}", docreqs.Update)
	route.Delete("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}", docreqs.Destroy)
	route.Post("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/upload", docreqs.Upload).
		Limits(web.Limits{Uploads: 11 << 20}).
		Middleware(secureupload.CSRF{})
	route.Post("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/vincular", docreqs.Attach)
	route.Post("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/validar", docreqs.Revalidate)
	route.Post("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/decisao", docreqs.Decide)
}

func registerCaseRoutes(route *routing.Router) {
	route.Get("/erp/juridico/processos", cases.Index)
	route.Get("/erp/juridico/processos/novo", cases.Create)
	route.Post("/erp/juridico/processos", cases.Store)
	route.Get("/erp/juridico/cases/{id}", cases.Show)
	route.Get("/erp/juridico/cases/{id}/editar", cases.Edit)
	route.Put("/erp/juridico/cases/{id}", cases.Update)
	route.Put("/erp/juridico/cases/{id}/confidencialidade", cases.UpdateConfidentiality)
	route.Post("/erp/juridico/cases/{id}/membros", cases.AddMember)
	route.Delete("/erp/juridico/cases/{id}/membros/{user_id}", cases.RemoveMember)
	route.Put("/erp/juridico/cases/{id}/sigilo-estrito", cases.SetStrict)
	route.Put("/erp/juridico/cases/{id}/desfecho", cases.UpdateOutcome)
	route.Post("/erp/juridico/cases/{id}/levantamento-sigilo", cases.LiftSecrecy)
	route.Post("/erp/juridico/cases/{id}/liberacao", cases.Release)
}

func registerStagnationRoutes(route *routing.Router) {
	route.Get("/erp/juridico/processos-parados", stagnation.Index)
	route.Post("/erp/juridico/processos-parados/{id}/descarte", stagnation.Dismiss)
	route.Get("/erp/juridico/processos-parados/regras", stagnation.Rules)
	route.Post("/erp/juridico/processos-parados/regras", stagnation.StoreRule)
	route.Put("/erp/juridico/processos-parados/regras/{id}", stagnation.UpdateRule)
	route.Delete("/erp/juridico/processos-parados/regras/{id}", stagnation.DestroyRule)
	route.Put("/erp/juridico/cases/{id}/prazos-legais-paralisacao", stagnation.UpdateStallPeriods)
}

func registerCalendarRoutes(route *routing.Router) {
	route.Get("/erp/juridico/calendario", calendar.Index)
	route.Get("/erp/juridico/calendario/novo", calendar.Create)
	route.Post("/erp/juridico/calendario", calendar.Store)
	route.Get("/erp/juridico/calendario/sugestoes", calendar.Suggestions)
	route.Get("/erp/juridico/calendario/sugestoes/{id}/aprovacao", calendar.ApprovalForm)
	route.Post("/erp/juridico/calendario/sugestoes/{id}/aprovacao", calendar.Approve)
	route.Post("/erp/juridico/calendario/sugestoes/{id}/rejeicao", calendar.Reject)
	route.Get("/erp/juridico/calendario/{id}/editar", calendar.Edit)
	route.Put("/erp/juridico/calendario/{id}", calendar.Update)
	route.Post("/erp/juridico/calendario/{id}/revogacao", calendar.Revoke)
	route.Post("/erp/juridico/prazos/revisoes/{id}/aceite", deadlinereviews.Accept)
	route.Post("/erp/juridico/prazos/revisoes/{id}/descarte", deadlinereviews.Dismiss)
}

func registerDeadlineRoutes(route *routing.Router) {
	route.Get("/erp/juridico/prazos", deadlines.Index)
	route.Get("/erp/juridico/prazos/novo", deadlines.Create)
	route.Get("/erp/juridico/prazos/calculo", deadlines.Preview)
	route.Post("/erp/juridico/prazos", deadlines.Store)
	route.Get("/erp/juridico/prazos/{id}", deadlines.Show)
	route.Post("/erp/juridico/prazos/{id}/atribuicao", deadlines.Assign)
	route.Post("/erp/juridico/prazos/{id}/inicio", deadlines.Start)
	route.Post("/erp/juridico/prazos/{id}/protocolo", deadlines.File).
		Limits(web.Limits{Uploads: 6 << 20}).
		Middleware(secureupload.CSRF{})
	route.Post("/erp/juridico/prazos/{id}/conclusao", deadlines.Complete)
	route.Post("/erp/juridico/prazos/{id}/devolucao", deadlines.Return)
	route.Get("/erp/juridico/prazos/{id}/{sub}/{proof_id}", deadlines.ShowProof).
		Where("sub", routing.In("comprovantes"))
}

func registerCourtEventRoutes(route *routing.Router) {
	route.Get("/erp/juridico/audiencias-pericias", courtevents.Index)
	route.Post("/erp/juridico/audiencias", courtevents.StoreHearing)
	route.Put("/erp/juridico/audiencias/{id}", courtevents.UpdateHearing)
	route.Delete("/erp/juridico/audiencias/{id}", courtevents.DestroyHearing)
	route.Post("/erp/juridico/audiencias/{id}/prazos", courtevents.StoreHearingDeadline)
	route.Post("/erp/juridico/pericias", courtevents.StoreExamination)
	route.Put("/erp/juridico/pericias/{id}", courtevents.UpdateExamination)
	route.Delete("/erp/juridico/pericias/{id}", courtevents.DestroyExamination)
	route.Post("/erp/juridico/pericias/{id}/prazos", courtevents.StoreExaminationDeadline)
}

func registerPublicationRoutes(route *routing.Router) {
	route.Get("/erp/juridico/publicacoes", publications.Index)
	route.Get("/erp/juridico/reconciliacao-cadernos", cadernoruns.Index)
	route.Get("/erp/juridico/publicacoes/{id}", publications.Show)
	route.Post("/erp/juridico/publicacoes/{id}/processo", publications.Link)
	route.Post("/erp/juridico/publicacoes/{id}/descarte", publications.Dismiss)
	route.Delete("/erp/juridico/publicacoes/{id}/descarte", publications.Restore)
	route.Post("/erp/juridico/publicacoes/{id}/prazos", publications.StoreDeadline)
}

func registerPublicationReviewRoutes(route *routing.Router) {
	route.Get("/erp/juridico/prazos/revisoes-publicacao/{id}", publicationreviews.Show)
	route.Get("/erp/juridico/prazos/revisoes-publicacao/{id}/calculo", publicationreviews.Preview)
	route.Post("/erp/juridico/prazos/revisoes-publicacao/{id}/decisao", publicationreviews.Store)
}

func registerDomicilioRoutes(route *routing.Router) {
	route.Get("/erp/juridico/domicilio", domicilio.Index)
	route.Post("/erp/juridico/domicilio", domicilio.Store)
	route.Get("/erp/juridico/domicilio/{id}", domicilio.Show)
	route.Put("/erp/juridico/domicilio/{id}", domicilio.Update)
	route.Put("/erp/juridico/domicilio/{id}/{action}", domicilio.DispatchPutAction).
		Where("action", routing.In("checklist", "credenciais", "monitoramento"))
	route.Post("/erp/juridico/domicilio/{id}/representantes", domicilio.StoreRepresentative)
	route.Delete("/erp/juridico/domicilio/{id}/representantes/{representative_id}", domicilio.DestroyRepresentative)
	route.Delete("/erp/juridico/domicilio/{id}/credenciais", domicilio.DestroyCredential)
	route.Post("/erp/juridico/domicilio/{id}/teste-conexao", domicilio.StoreConnectionTest)
	route.Get("/erp/juridico/domicilio/comunicacoes/{id}", domicilio.ShowCommunication)
	route.Put("/erp/juridico/domicilio/comunicacoes/{id}", domicilio.UpdateCommunication)
	route.Post("/erp/juridico/domicilio/comunicacoes/{id}/abertura", domicilio.StoreOpening)
	route.Post("/erp/juridico/domicilio/comunicacoes/{id}/tarefa", domicilio.StoreJustificationTask)
}

func registerProcessMonitoringRoutes(route *routing.Router) {
	route.Get("/erp/juridico/monitoramento", processmonitoring.Index)
	route.Post("/erp/juridico/monitoramento", processmonitoring.Enable)
	route.Post("/erp/juridico/monitoramento/{id}/desativar", processmonitoring.Disable)
	route.Post("/erp/juridico/cases/{case_id}/andamentos/{id}/leitura", processmonitoring.Read)
	route.Post("/erp/juridico/cases/{case_id}/andamentos/{id}/triagem", processmonitoring.Triage)
}

func registerObligationRoutes(route *routing.Router) {
	route.Get("/erp/juridico/vencimentos", obligations.Index)
	route.Post("/erp/juridico/vencimentos", obligations.Store)
	route.Get("/erp/juridico/vencimentos/exportar.csv", obligations.Export)
	route.Post("/erp/juridico/vencimentos/{id}/acao", obligations.Close)
	route.Post("/erp/juridico/vencimentos/{id}/adiamento", obligations.Snooze)
	route.Post("/erp/juridico/vencimentos/{id}/responsavel", obligations.Reassign)
}

func registerDocumentTemplateRoutes(route *routing.Router) {
	route.Get("/erp/juridico/modelos", doctemplates.Index)
	route.Post("/erp/juridico/modelos", doctemplates.StoreTemplate)
	route.Post("/erp/juridico/modelos/clausulas", doctemplates.StoreClause)
	route.Post("/erp/juridico/modelos/clausulas/{id}/versoes", doctemplates.StoreClauseVersion)
	route.Post("/erp/juridico/modelos/clausulas/{id}/ativo", doctemplates.SetClauseActive)
	route.Post("/erp/juridico/modelos/carregar-iniciais", doctemplates.LoadStarter)
	route.Post("/erp/juridico/modelos/{id}/versoes", doctemplates.StoreTemplateVersion)
	route.Post("/erp/juridico/modelos/{id}/publicar", doctemplates.Publish)
	route.Post("/erp/juridico/modelos/{id}/despublicar", doctemplates.Unpublish)
	route.Get("/erp/juridico/modelos/{id}/gerar", doctemplates.GenerateForm)
	route.Post("/erp/juridico/modelos/{id}/gerar", doctemplates.Generate)
}

func registerSignatureRoutes(route *routing.Router) {
	route.Get("/erp/juridico/assinaturas", signatures.Index)
	route.Post("/erp/juridico/assinaturas", signatures.Store)
	route.Post("/erp/juridico/assinaturas/{id}/envio", signatures.Send)
	route.Post("/erp/juridico/assinaturas/{id}/consultar", signatures.Consult)
	route.Post("/erp/juridico/assinaturas/{id}/cancelamento", signatures.Cancel)
}
