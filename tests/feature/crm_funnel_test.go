package feature_test

import (
	"fmt"
	"net/url"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/eventtest"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestFunnelMovesValidateLossConvertAndReopen(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Pessoa de teste")
	initial := funnelStageID(t, env.client, env.firm.ID, "Novo")
	lost := funnelStageID(t, env.client, env.firm.ID, "Perdido")
	won := funnelStageID(t, env.client, env.firm.ID, "Ganho")
	fake := eventtest.New(env.client, eventtest.Only(events.OpportunityStageChanged{}, events.OpportunityLost{}, events.OpportunityWon{}))
	assertInvalidLossReasonsBlocked(t, env, fake, oppID, lost)
	assertLoseThenReopenFlow(t, env, fake, oppID, initial, lost)
	assertWinThenReopenFlow(t, env, fake, contactID, oppID, initial, won)
}

func assertInvalidLossReasonsBlocked(t *testing.T, env funnelEnv, fake *eventtest.Fake, oppID, lost int64) {
	t.Helper()
	path := fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, oppID)
	env.client.ActingAs(&env.admin).PatchJSON(path, map[string]any{"stage_id": lost}).AssertStatus(422)
	env.client.ActingAs(&env.admin).PatchJSON(path, map[string]any{"stage_id": lost, "loss_reason": "free text"}).AssertStatus(422)
	fake.AssertNothingDispatched()
}

func assertLoseThenReopenFlow(t *testing.T, env funnelEnv, fake *eventtest.Fake, oppID, initial, lost int64) {
	t.Helper()
	reason := "preco"
	moveFunnelCard(t, env.client, env.admin, oppID, lost, &reason)
	fake.AssertDispatched(func(e events.OpportunityLost) bool {
		return e.FirmID == env.firm.ID && e.OpportunityID == oppID
	})
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "id": oppID, "status": "lost", "loss_reason": "preco"})
	lostSet, _ := db.SelectOne[bool](env.client.Context(), "SELECT lost_at IS NOT NULL FROM opportunities WHERE id = ?", oppID)
	if !lostSet {
		t.Fatal("expected lost_at to be set")
	}
	moveFunnelCard(t, env.client, env.admin, oppID, initial, nil)
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "id": oppID, "status": "open", "lost_at": nil, "loss_reason": nil})
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "opportunity.stage_changed", "subject_id": oppID})
}

func assertWinThenReopenFlow(t *testing.T, env funnelEnv, fake *eventtest.Fake, contactID, oppID, initial, won int64) {
	t.Helper()
	moveFunnelCard(t, env.client, env.admin, oppID, won, nil)
	fake.AssertDispatched(func(e events.OpportunityWon) bool { return e.OpportunityID == oppID })
	fake.AssertDispatched(func(e events.OpportunityStageChanged) bool {
		return e.FromStageID == initial && e.ToStageID == won
	})
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": contactID, "contact_type": "client", "status": "converted", "legal_basis": "lgpd_7_v"})
	moveFunnelCard(t, env.client, env.admin, oppID, initial, nil)
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "id": oppID, "status": "open", "won_at": nil})
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": contactID, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"})
}

func TestFunnelScopesBoardStagesOpportunitiesAndInteractions(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	foreignFirm := tests.FirmIn(t, env.client)
	foreignAdmin := foreignFirm.Admin()
	localContact, localOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Local")
	foreignContact, foreignOpp := funnelIntake(t, env.client, foreignFirm.Model.ID, foreignAdmin.User, "Outro escritório")
	foreignStage := funnelStageID(t, env.client, foreignFirm.Model.ID, "Novo")
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.admin)).Get(funnelBoardPath), "Erp/Crm/Funnel", map[string]any{
		"opportunities.0.id": localOpp, "opportunities.0.age_days": float64(0),
	})
	assertFunnelForeignIDOR404(t, env, localContact, localOpp, foreignContact, foreignOpp, foreignStage)
}

func assertFunnelForeignIDOR404(t *testing.T, env funnelEnv, localContact, localOpp, foreignContact, foreignOpp, foreignStage int64) {
	t.Helper()
	adm := env.client.ActingAs(&env.admin)
	adm.Get(fmt.Sprintf("/erp/crm/contacts/%d", foreignContact)).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, foreignOpp), map[string]any{"stage_id": foreignStage}).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, localOpp), map[string]any{"stage_id": foreignStage}).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, foreignStage), map[string]any{"name": "Outro nome"}).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, foreignOpp), map[string]any{"title": "Teste", "practice_area": "outro"}).AssertNotFound()
	assertInteractionOppScope(t, env, localContact, localOpp, foreignOpp)
}

func assertInteractionOppScope(t *testing.T, env funnelEnv, localContact, localOpp, foreignOpp int64) {
	t.Helper()
	path := fmt.Sprintf("/erp/crm/contacts/%d/interactions", localContact)
	base := map[string]any{"kind": "agendamento", "direction": "interna", "occurred_at": "2026-12-03T09:00", "summary": "Horário confirmado."}
	base["opportunity_id"] = foreignOpp
	env.client.ActingAs(&env.admin).PatchJSON(path, base)
	env.client.ActingAs(&env.admin).PostJSON(path, base).AssertNotFound()
	base["opportunity_id"] = localOpp
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(path, base).AssertRedirectContains("/erp/crm/contacts/")
	env.client.AssertDatabaseHas("contact_interactions", db.Values{"firm_id": env.firm.ID, "contact_id": localContact, "opportunity_id": localOpp})
}

func TestFunnelRolesAndStageInvariants(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Teste de acesso")
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.collaborator)).Get(funnelBoardPath), "Erp/Crm/Funnel", map[string]any{"can_move": false})
	memberID := grantProfilePermission(t, env.client, env.firm.ID, env.collaborator.ID, "crm.funnel.manage")
	assertCollaboratorEOABBoundaries(t, env, oppID, memberID)
	assertStageDeleteAndReorderLifecycle(t, env)
}

func assertCollaboratorEOABBoundaries(t *testing.T, env funnelEnv, oppID, collabMemberID int64) {
	t.Helper()
	collab := env.client.ActingAs(&env.collaborator)
	for _, name := range []string{"Perdido", "Ganho", "Proposta enviada"} {
		stageID := funnelStageID(t, env.client, env.firm.ID, name)
		tests.AssertForbidden(t, collab.PatchJSON(fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, oppID), map[string]any{"stage_id": stageID}))
	}
	tests.AssertForbidden(t, collab.PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, oppID), map[string]any{"title": "Rótulo", "practice_area": "civel"}))
	env.client.ActingAs(&env.admin).PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, oppID),
		map[string]any{"title": "Rótulo", "practice_area": "civel", "responsible_member_id": collabMemberID}).AssertStatus(422)
	tests.AssertForbidden(t, collab.PostJSON(funnelBoardPath+"/etapas", map[string]any{"name": "Nova etapa"}))
}

func assertStageDeleteAndReorderLifecycle(t *testing.T, env funnelEnv) {
	t.Helper()
	adm := env.client.ActingAs(&env.admin)
	for _, name := range []string{"Perdido", "Ganho", "Novo"} {
		adm.DeleteJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, funnelStageID(t, env.client, env.firm.ID, name))).AssertStatus(422)
	}
	adm.WithoutRedirects().PostJSON(funnelBoardPath+"/etapas", map[string]any{"name": "Retorno"}).AssertRedirect(funnelBoardPath)
	added := funnelStageID(t, env.client, env.firm.ID, "Retorno")
	adm.WithoutRedirects().PatchJSON(fmt.Sprintf("%s/etapas/%d/posicao", funnelBoardPath, added), map[string]any{"direction": "earlier"}).AssertRedirect(funnelBoardPath)
	tests.Visit(adm).Get(funnelBoardPath).AssertProp("stages.3.name", "Retorno")
	adm.WithoutRedirects().DeleteJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, added)).AssertRedirect(funnelBoardPath)
}

func TestFunnelPublicIntakeOpensAGenericCardInTheFirstOpenStage(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	site := firm.PublishedSite()
	services.From(firm.Client.Context()).SiteCapturer = crmcapture.SiteCapturer{}
	firm.Client.From(site+"/").Post(site+"/chatbot/leads", url.Values{
		"name": {"Marina Alves"}, "email": {"marina@example.com"},
		"subject": {"Assunto sigiloso"}, "description": {"Detalhes da triagem."}, "privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()
	firm.Client.From(site+"/contato").Post(site+"/contato", url.Values{
		"first_name": {"Paulo"}, "last_name": {"Lima"}, "email": {"paulo@example.com"},
		"phone": {"11999990000"}, "message": {"Mensagem do formulário."}, "privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()
	assertGenericInitialTitle(t, firm, firm.Stage("Novo").ID, "marina@example.com", "paulo@example.com")
}

func assertGenericInitialTitle(t *testing.T, firm *tests.Firm, stageID int64, emails ...string) {
	t.Helper()
	for _, email := range emails {
		title, err := db.SelectOne[string](firm.Client.Context(), `SELECT o.title FROM opportunities o
			JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
			WHERE o.firm_id = ? AND c.email = ? AND o.stage_id = ? AND o.status = 'open'`, firm.Model.ID, email, stageID)
		if err != nil || title != "Atendimento inicial" {
			t.Fatalf("email=%s title=%q err=%v", email, title, err)
		}
	}
}

func TestFunnelRejectsForeignContactsAndStageChangesBeforeValidation(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	foreignFirm := tests.FirmIn(t, env.client)
	foreignContact := foreignFirm.Contact()
	foreignStage := foreignFirm.Stage("Triagem").ID
	adm := env.client.ActingAs(&env.admin)
	adm.PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", foreignContact.ID), map[string]any{}).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d/posicao", funnelBoardPath, foreignStage), map[string]any{"direction": "sideways"}).AssertNotFound()
	adm.DeleteJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, foreignStage)).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, foreignStage), map[string]any{}).AssertNotFound()
	env.client.AssertDatabaseHas("funnel_stages", db.Values{"firm_id": foreignFirm.Model.ID, "id": foreignStage, "name": "Triagem"})
	assertSecondaryOpportunityCreation(t, env)
}

func assertSecondaryOpportunityCreation(t *testing.T, env funnelEnv) {
	t.Helper()
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Nova matéria")
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().
		PostJSON(detail+"/opportunities", map[string]any{"title": "Revisão contratual", "practice_area": "empresarial"}).
		AssertRedirect(detail)
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "contact_id": contactID, "title": "Revisão contratual", "practice_area": "empresarial", "status": "open"})
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.admin)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{
		"opportunities.0.title": "Revisão contratual", "can_edit_opportunities": true,
	})
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.collaborator)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{
		"can_edit_opportunities": false,
	}).AssertProp("opportunity_members", []any{})
}

func TestFunnelLetsCollaboratorsMoveOnlyAdministrativeStages(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Agendamento")
	path := fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, oppID)
	triagem := funnelStageID(t, env.client, env.firm.ID, "Triagem")
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.collaborator)).Get(funnelBoardPath), "Erp/Crm/Funnel",
		map[string]any{"can_move": false, "can_manage_stages": false})
	tests.AssertForbidden(t, env.client.ActingAs(&env.collaborator).PatchJSON(path, map[string]any{"stage_id": triagem}))
	grantProfilePermission(t, env.client, env.firm.ID, env.collaborator.ID, "crm.funnel.manage")
	env.client.ActingAs(&env.collaborator).WithoutRedirects().PatchJSON(path, map[string]any{"stage_id": triagem}).AssertRedirect(funnelBoardPath)
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "id": oppID, "stage_id": triagem})
	assertLossReasonValidationOnStageMove(t, env, path, triagem)
}

func assertLossReasonValidationOnStageMove(t *testing.T, env funnelEnv, path string, triagem int64) {
	t.Helper()
	novo := funnelStageID(t, env.client, env.firm.ID, "Novo")
	lost := funnelStageID(t, env.client, env.firm.ID, "Perdido")
	env.client.ActingAs(&env.admin).PatchJSON(path, map[string]any{"stage_id": novo, "loss_reason": "preco"}).AssertStatus(422)
	env.client.ActingAs(&env.admin).PatchJSON(path, map[string]any{"stage_id": lost, "loss_reason": "Cliente difícil"}).AssertStatus(422)
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "stage_id": triagem, "loss_reason": nil})
}

func TestFunnelRejectsBlankStageNamesAndTitles(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Espaços")
	novo := funnelStageID(t, env.client, env.firm.ID, "Novo")
	adm := env.client.ActingAs(&env.admin)
	adm.PostJSON(funnelBoardPath+"/etapas", map[string]any{"name": "   "}).AssertStatus(422)
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, novo), map[string]any{"name": "   "}).AssertStatus(422)
	adm.PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", contactID), map[string]any{"title": "   ", "practice_area": "civel"}).AssertStatus(422)
	adm.PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, oppID), map[string]any{"title": "   ", "practice_area": "civel"}).AssertStatus(422)
}

func TestFunnelReopenAndRevocationFollowTheFactsNotTheContactType(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	assertWinReopenLoseClear(t, env)
	assertSecondWonKeepsClientAndRetainsConsent(t, env)
	assertLinkedCaseRetainsConsentAfterReopen(t, env)
	assertLegacyClientWithoutGroundClearsTextOnRevoke(t, env)
	assertLegacyClientNeverDemotedOnReopen(t, env)
}

func assertWinReopenLoseClear(t *testing.T, env funnelEnv) {
	t.Helper()
	novo, won, lost := funnelStageID(t, env.client, env.firm.ID, "Novo"), funnelStageID(t, env.client, env.firm.ID, "Ganho"), funnelStageID(t, env.client, env.firm.ID, "Perdido")
	lead, opp := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, "Reaberta")
	moveFunnelCard(t, env.client, env.admin, opp, won, nil)
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "contact.converted", "subject_id": lead})
	moveFunnelCard(t, env.client, env.admin, opp, novo, nil)
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": lead, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"})
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "contact.reverted_to_lead", "subject_id": lead})
	reason := "preco"
	moveFunnelCard(t, env.client, env.admin, opp, lost, &reason)
	revokeSensitiveConsent(t, env.client, env.admin, lead)
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": lead, "status": "revoked", "disposition": "cleared"})
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": lead, "subject": nil, "description": nil})
}

func assertSecondWonKeepsClientAndRetainsConsent(t *testing.T, env funnelEnv) {
	t.Helper()
	novo, won := funnelStageID(t, env.client, env.firm.ID, "Novo"), funnelStageID(t, env.client, env.firm.ID, "Ganho")
	clientID, first := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, "Cliente ganho")
	env.client.ActingAs(&env.admin).WithoutRedirects().
		PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", clientID), map[string]any{"title": "Segunda matéria", "practice_area": "civel"}).AssertRedirectContains("/erp/crm/contacts/")
	second, _ := db.SelectOne[int64](env.client.Context(), "SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ? AND id <> ?", env.firm.ID, clientID, first)
	moveFunnelCard(t, env.client, env.admin, first, won, nil)
	moveFunnelCard(t, env.client, env.admin, second, won, nil)
	moveFunnelCard(t, env.client, env.admin, first, novo, nil)
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": clientID, "contact_type": "client", "status": "converted"})
	revokeSensitiveConsent(t, env.client, env.admin, clientID)
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": clientID, "status": "revoked", "disposition": "retained_art_11_ii_d"})
}

func assertLinkedCaseRetainsConsentAfterReopen(t *testing.T, env funnelEnv) {
	t.Helper()
	novo, won := funnelStageID(t, env.client, env.firm.ID, "Novo"), funnelStageID(t, env.client, env.firm.ID, "Ganho")
	litigant, matter := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, "Com processo")
	tests.Insert(t, env.client, &models.LegalCase{FirmID: env.firm.ID, ContactID: &litigant, Title: "Processo CRM"})
	moveFunnelCard(t, env.client, env.admin, matter, won, nil)
	moveFunnelCard(t, env.client, env.admin, matter, novo, nil)
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": litigant, "contact_type": "client"})
	revokeSensitiveConsent(t, env.client, env.admin, litigant)
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": litigant, "status": "revoked", "disposition": "retained_art_11_ii_d"})
}

func assertLegacyClientWithoutGroundClearsTextOnRevoke(t *testing.T, env funnelEnv) {
	t.Helper()
	legacyClient, _ := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, "Cliente antigo")
	_, _ = db.Exec(env.client.Context(), "UPDATE contacts SET contact_type = 'client', status = 'active' WHERE id = ?", legacyClient)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", legacyClient), map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-03T09:00", "summary": "Resumo jurídico",
	}).AssertRedirectContains("/erp/crm/contacts/")
	revokeSensitiveConsent(t, env.client, env.admin, legacyClient)
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": legacyClient, "status": "revoked", "disposition": "cleared"})
	env.client.AssertDatabaseMissing("contact_interactions", db.Values{"firm_id": env.firm.ID, "contact_id": legacyClient, "summary_cleared_by_id": nil})
}

func assertLegacyClientNeverDemotedOnReopen(t *testing.T, env funnelEnv) {
	t.Helper()
	novo, won := funnelStageID(t, env.client, env.firm.ID, "Novo"), funnelStageID(t, env.client, env.firm.ID, "Ganho")
	legacy := tests.Insert(t, env.client, &models.Contact{
		FirmID: env.firm.ID, ContactType: models.ContactClient, Status: models.ContactActive, Source: models.SourceManual, Name: "Legado",
	})
	card := tests.Insert(t, env.client, &models.Opportunity{FirmID: env.firm.ID, ContactID: legacy.ID, StageID: novo, Title: "Matéria"})
	moveFunnelCard(t, env.client, env.admin, card.ID, won, nil)
	moveFunnelCard(t, env.client, env.admin, card.ID, novo, nil)
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "id": legacy.ID, "contact_type": "client", "status": "active"})
}
