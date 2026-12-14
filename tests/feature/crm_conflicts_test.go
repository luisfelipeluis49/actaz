package feature_test

import (
	"context"
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func sealText(ctx context.Context, c *models.LegalCase, text models.CaseText) error {
	return legalcase.WriteText(ctx, c, text, true)
}

func TestWinRequiresClearanceForEachCurrentHit(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	lead, opp := openConflictOpportunity(t, env.firm, "Pessoa assistida")
	inactiveClient(t, env.firm, "Companhia Árvore Ltda.")
	mustExecConflict(t, env.firm, "UPDATE opportunities SET responsible_member_id = ? WHERE firm_id = ? AND id = ?",
		env.lawyer.Membership.ID, env.firm.Model.ID, opp.ID)
	won := stageByKind(t, env.firm, "won")

	saved := postParty(env.admin, opp.ID, "companhia arvore", "529.982.247-25").AssertOK()
	saved.AssertJSONPath("report.hits.0.kind", "exact_name")
	snap := jsonStringProp(t, saved, "report.snapshot")
	moveOpportunityStage(env.admin, opp.ID, won).AssertStatus(409).AssertJSONPath("hits.0.name", "Companhia Árvore Ltda.")
	env.firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.Model.ID, "id": lead.ID, "contact_type": "lead"})
	env.firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.Model.ID, "subject_id": opp.ID, "action": "opportunity.conflict_blocked"})
	assertClearanceStep(t, env, opp.ID, won, snap, lead.ID)
}

func assertClearanceStep(t *testing.T, env conflictActorEnv, oppID, won int64, snap string, leadID int64) {
	t.Helper()
	tests.AssertForbidden(t, postClearance(env.collaborator, oppID, snap, conflictJustification))
	postClearance(env.lawyer, oppID, snap, conflictJustification).AssertOK().AssertJSONPath("report.hits.0.cleared", true)
	inactiveClient(t, env.firm, "Companhia Arvore EPP")
	blocked := moveOpportunityStage(env.admin, oppID, won).AssertStatus(409)
	refreshed := jsonStringProp(t, blocked, "snapshot")
	postClearance(env.admin, oppID, snap, conflictJustification).AssertStatus(409)
	postClearance(env.admin, oppID, refreshed, conflictJustification).AssertOK()
	env.admin.Client().WithoutRedirects().PatchJSON(conflictPath(oppID, "etapa"), map[string]any{"stage_id": won}).AssertRedirect("/erp/crm/funil")
	env.firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.Model.ID, "id": leadID, "contact_type": "client"})
}

func TestMatchingIsFirmScopedAndEditorIsLegalTriage(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	foreign := env.firm.Another()
	_, localOpp := openConflictOpportunity(t, env.firm, "Contato local")
	_, foreignOpp := openConflictOpportunity(t, foreign, "Contato estrangeiro")
	overseas := inactiveClient(t, foreign, "Sociedade Girassol")
	partyID, _ := db.SelectOne[int64](env.firm.Client.Context(),
		`INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
		 VALUES (?, ?, ?, 'sociedade girassol') RETURNING id`, foreign.Model.ID, foreignOpp.ID, overseas.Name)

	postParty(env.admin, localOpp.ID, "Sociedade Girassol").AssertOK().AssertJSONPath("report.hits", []any{})
	jsonClient := tests.JSON(env.admin.Client())
	tests.AssertNotFound(t, jsonClient.GetJSON(conflictPath(foreignOpp.ID, "partes-contrarias")),
		jsonClient.GetJSON(conflictPath(foreignOpp.ID+99999, "partes-contrarias")))
	env.admin.Client().DeleteJSON(conflictPath(localOpp.ID, fmt.Sprintf("partes-contrarias/%d", partyID))).AssertNotFound()
	postClearance(env.admin, foreignOpp.ID, "", conflictJustification).AssertNotFound()
	tests.AssertForbidden(t, env.collaborator.Client().Get(conflictPath(localOpp.ID, "partes-contrarias")))
	tests.AssertForbidden(t, postParty(env.collaborator, localOpp.ID, "Sociedade Girassol"))
}

func TestChecksCNPJAndSimilarityAndSupportsExactOnlyFallback(t *testing.T) {
	env := newConflictEnv(t)
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa atendida")
	registered := inactiveClient(t, env.firm, "Nome empresarial anterior")
	mustExecConflict(t, env.firm, `INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj) VALUES (?, ?, ?, '11222333000181')`,
		env.firm.Model.ID, registered.ID, registered.Name)
	inactiveClient(t, env.firm, "Escritório Mirante")
	saved := postParty(env.admin, opp.ID, "Nome novo", "11.222.333/0001-81").AssertOK().AssertJSONPath("report.hits.0.kind", "document")
	tests.AssertNoLeak(t, saved, "11222333000181")
	assertEncryptedPartyDocAndSimilarity(t, env, opp.ID)
}

func assertEncryptedPartyDocAndSimilarity(t *testing.T, env conflictActorEnv, oppID int64) {
	t.Helper()
	row, _ := db.SelectOne[struct {
		Doc   string `db:"document"`
		Index string `db:"document_index"`
	}](env.firm.Client.Context(), "SELECT document, document_index FROM opportunity_opposing_parties WHERE firm_id = ? AND opportunity_id = ?", env.firm.Model.ID, oppID)
	enc, _ := crypt.From(env.firm.Client.Context())
	if got, err := enc.DecryptString(row.Doc); err != nil || got != "11222333000181" {
		t.Fatalf("decrypt=%q err=%v", got, err)
	}
	localIdx, _ := crmconflicts.DocumentIndex(env.firm.Client.Context(), env.firm.Model.ID, "11222333000181")
	foreignIdx, _ := crmconflicts.DocumentIndex(env.firm.Client.Context(), env.firm.Another().Model.ID, "11222333000181")
	if row.Index != localIdx || row.Index == foreignIdx {
		t.Fatalf("index mismatch: %s vs %s / %s", row.Index, localIdx, foreignIdx)
	}
	postParty(env.admin, oppID, "Escritorio Miranti").AssertOK().AssertJSONPath("report.similar_names_available", true).AssertJSONPath("report.hits.1.kind", "similar_name")
	mustExecConflict(t, env.firm, "DROP FUNCTION crm_conflict_similarity(text,text)")
	fb := env.admin.Client().PostJSON(conflictPath(oppID, "verificacoes-de-conflito"), nil).AssertOK()
	fb.AssertJSONPath("report.similar_names_available", false).AssertJSONCount("report.hits", 1)
}

func TestScreensBetweenTwoLeadsInEachDirection(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	_, first := openConflictOpportunity(t, env.firm, "Empresa Canário Ltda.")
	_, second := openConflictOpportunity(t, env.firm, "Empresa Cerejeira")
	postParty(env.admin, first.ID, "Empresa Cerejeira S/A").AssertOK().AssertJSONPath("report.hits", []any{})
	env.admin.Client().PostJSON(conflictPath(second.ID, "verificacoes-de-conflito"), nil).AssertOK().
		AssertJSONPath("report.hits.0.source", "lead_opponent")
	postParty(env.admin, second.ID, "Terceiro sem relação").AssertOK()
	env.admin.Client().PostJSON(conflictPath(first.ID, "verificacoes-de-conflito"), nil).AssertOK().
		AssertJSONPath("report.hits.0.source", "lead")
}

func TestSealedCaseHitsReuseVisibilityAndStayRedactedInWinErrors(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	_, opp := openConflictOpportunity(t, env.firm, "Titular da consulta")
	partyName := "Escritório Mirante"
	c := sealCaseWithOpponent(t, env.firm, env.admin, partyName)

	saved := postParty(env.lawyer, opp.ID, "Escritório Miranti").AssertOK()
	saved.AssertJSONPath("report.hits.0.name", "Possível conflito com processo sigiloso").
		AssertJSONPath("report.hits.0.case_id", nil).AssertJSONPath("report.hits.0.kind", nil)
	tests.AssertNoLeak(t, saved, partyName)
	env.admin.Client().PostJSON(conflictPath(opp.ID, "verificacoes-de-conflito"), nil).AssertOK().
		AssertJSONPath("report.hits.0.case_id", c.ID).AssertJSONPath("report.hits.0.name", partyName).AssertJSONPath("report.hits.0.kind", "similar_name")
	won := stageByKind(t, env.firm, "won")
	moveOpportunityStage(env.admin, opp.ID, won).AssertStatus(409).
		AssertJSONPath("hits.0.name", "Possível conflito com processo sigiloso").AssertJSONPath("hits.0.case_id", nil)
}

func TestClearanceEvidenceIsEncryptedAndAppendOnly(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa interessada")
	inactiveClient(t, env.firm, "Empresa Violeta")
	saved := postParty(env.admin, opp.ID, "Empresa Violeta").AssertOK()
	snap := jsonStringProp(t, saved, "report.snapshot")
	tests.AssertForbidden(t, postClearance(env.lawyer, opp.ID, snap, conflictJustification))
	tests.AssertValidation422(t, postClearance(env.admin, opp.ID, snap, "Muito curto"), "justification")
	postClearance(env.admin, opp.ID, snap, conflictJustification).AssertOK()
	assertAppendOnlyClearance(t, env, opp.ID)
}

func assertAppendOnlyClearance(t *testing.T, env conflictActorEnv, oppID int64) {
	t.Helper()
	row, _ := db.SelectOne[struct {
		ID   int64  `db:"id"`
		Just string `db:"justification"`
	}](env.firm.Client.Context(), "SELECT id, justification FROM conflict_clearances WHERE firm_id = ? AND opportunity_id = ?", env.firm.Model.ID, oppID)
	enc, _ := crypt.From(env.firm.Client.Context())
	if dec, err := enc.DecryptString(row.Just); err != nil || dec != conflictJustification || row.Just == conflictJustification {
		t.Fatalf("decrypted=%q err=%v", dec, err)
	}
	for _, stmt := range []string{"UPDATE conflict_clearances SET justification = 'alterada'", "DELETE FROM conflict_clearances", "TRUNCATE conflict_clearances"} {
		err := db.Transaction(env.firm.Client.Context(), func(ctx context.Context) error { _, e := db.Exec(ctx, stmt); return e })
		if err == nil || !strings.Contains(err.Error(), "Conflict clearance evidence is append-only") {
			t.Fatalf("%s expected append-only error, got %v", stmt, err)
		}
	}
	env.firm.Client.AssertDatabaseHas("conflict_clearances", db.Values{"firm_id": env.firm.Model.ID, "opportunity_id": oppID, "id": row.ID})
}

func TestRotatesConflictEvidenceWithoutChangingAuditFingerprints(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	_, opp := openConflictOpportunity(t, firm, "Pessoa da consulta")
	digits := "52998224725"
	mustExecConflict(t, firm, `INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
		VALUES (?, ?, 'Pessoa Adversa', 'pessoa adversa', ?, repeat('a', 64))`, firm.Model.ID, opp.ID, old.EncryptString(digits))
	mustExecConflict(t, firm, `INSERT INTO conflict_clearances (firm_id, opportunity_id, actor_user_id, justification, fingerprints)
		VALUES (?, ?, ?, ?, '["historical-fingerprint"]'::jsonb)`, firm.Model.ID, opp.ID, admin.User.ID, old.EncryptString(conflictJustification))

	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertRotatedConflictEvidence(t, firm, opp.ID, current, digits)
}

func assertRotatedConflictEvidence(t *testing.T, firm *tests.Firm, oppID int64, current *crypt.Encrypter, digits string) {
	t.Helper()
	party, _ := db.SelectOne[struct {
		Doc   string `db:"document"`
		Index string `db:"document_index"`
	}](firm.Client.Context(), "SELECT document, document_index FROM opportunity_opposing_parties WHERE firm_id = ? AND opportunity_id = ?", firm.Model.ID, oppID)
	doc, err := current.DecryptString(party.Doc)
	wantIdx, _ := crmconflicts.DocumentIndex(firm.Client.Context(), firm.Model.ID, digits)
	if err != nil || doc != digits || party.Index != wantIdx {
		t.Fatalf("doc=%q idx=%s want=%s err=%v", doc, party.Index, wantIdx, err)
	}
	cl, _ := db.SelectOne[struct {
		Just string `db:"justification"`
		Fps  string `db:"fingerprints"`
	}](firm.Client.Context(), "SELECT justification, fingerprints::text AS fingerprints FROM conflict_clearances WHERE firm_id = ? AND opportunity_id = ?", firm.Model.ID, oppID)
	if just, err := current.DecryptString(cl.Just); err != nil || just != conflictJustification || cl.Fps != `["historical-fingerprint"]` {
		t.Fatalf("just=%q fps=%s err=%v", just, cl.Fps, err)
	}
}

func TestResponsibleLawyerClearsOnlyVisibleHits(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa interessada")
	inactiveClient(t, env.firm, "Companhia Mariana")
	mustExecConflict(t, env.firm, "UPDATE opportunities SET responsible_member_id = ? WHERE firm_id = ? AND id = ?",
		env.lawyer.Membership.ID, env.firm.Model.ID, opp.ID)
	cases := []int64{
		sealCaseWithOpponent(t, env.firm, env.admin, "Companhia Marina").ID,
		sealCaseWithOpponent(t, env.firm, env.admin, "Companhia Mariena").ID,
	}
	saved := postParty(env.lawyer, opp.ID, "Companhia Mariana").AssertOK().AssertJSONCount("report.hits", 2)
	snap := jsonStringProp(t, saved, "report.snapshot")
	env.firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.Model.ID, "subject_id": opp.ID, "user_id": env.lawyer.User.ID, "action": "opportunity.conflict_checked"})
	postClearance(env.lawyer, opp.ID, snap, conflictJustification).AssertOK().AssertJSONPath("report.hits.0.cleared", true).
		AssertJSONPath("report.hits.1.cleared", false).AssertJSONPath("report.can_clear", false).AssertJSONPath("report.unresolved", true)
	assertAdminClearsVisibleSealedCases(t, env, opp.ID, cases)
}

func assertAdminClearsVisibleSealedCases(t *testing.T, env conflictActorEnv, oppID int64, cases []int64) {
	t.Helper()
	won := stageByKind(t, env.firm, "won")
	moveOpportunityStage(env.lawyer, oppID, won).AssertStatus(409)
	visible := env.admin.Client().PostJSON(conflictPath(oppID, "verificacoes-de-conflito"), nil).AssertOK().AssertJSONCount("report.hits", 3)
	for _, cid := range cases {
		env.firm.Client.AssertDatabaseHas("sealed_case_views", db.Values{"firm_id": env.firm.Model.ID, "legal_case_id": cid, "user_id": env.admin.User.ID, "surface": "crm_conflicts"})
		env.firm.Client.AssertDatabaseMissing("sealed_case_views", db.Values{"firm_id": env.firm.Model.ID, "legal_case_id": cid, "user_id": env.lawyer.User.ID})
	}
	snap := jsonStringProp(t, visible, "report.snapshot")
	postClearance(env.admin, oppID, snap, conflictJustification).AssertOK().AssertJSONPath("report.unresolved", false)
	env.admin.Client().WithoutRedirects().PatchJSON(conflictPath(oppID, "etapa"), map[string]any{"stage_id": won}).AssertRedirect("/erp/crm/funil")
}

func TestOpposingPartiesStillBlockAfterAWinOrLoss(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	won, lost := stageByKind(t, env.firm, "won"), stageByKind(t, env.firm, "lost")
	for _, outcome := range []int64{won, lost} {
		subject := fmt.Sprintf("Pereira Vitoriosa %d", outcome)
		_, first := openConflictOpportunity(t, env.firm, fmt.Sprintf("Cliente Original %d", outcome))
		postParty(env.admin, first.ID, subject).AssertOK()
		reason := ""
		if outcome == lost {
			reason = "outro"
		}
		moveOpportunityStage(env.admin, first.ID, outcome, reason).AssertRedirect("/erp/crm/funil")
		_, second := openConflictOpportunity(t, env.firm, subject)
		res := moveOpportunityStage(env.admin, second.ID, won).AssertStatus(409)
		assertContainsText(t, res.Body, `"lead_opponent"`)
	}
	assertClientBlocksAfterWin(t, env, won)
}

func assertClientBlocksAfterWin(t *testing.T, env conflictActorEnv, won int64) {
	t.Helper()
	_, first := openConflictOpportunity(t, env.firm, "Sociedade Campos Verdes")
	_, second := openConflictOpportunity(t, env.firm, "Empreendimentos Lavanda")
	moveOpportunityStage(env.admin, second.ID, won).AssertRedirect("/erp/crm/funil")
	postParty(env.admin, first.ID, "Empreendimentos Lavanda").AssertOK()
	res := moveOpportunityStage(env.admin, first.ID, won).AssertStatus(409)
	assertContainsText(t, res.Body, `"client"`)
}

func TestClosedOpportunitiesRejectPartyChanges(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	won, lost := stageByKind(t, env.firm, "won"), stageByKind(t, env.firm, "lost")
	for _, outcome := range []int64{won, lost} {
		_, opp := openConflictOpportunity(t, env.firm, "Pessoa atendida")
		saved := postParty(env.admin, opp.ID, "Terceiro sem relação").AssertOK()
		var partyID int64
		saved.AssertJSONPathWhere("parties.0.id", func(id float64) bool { partyID = int64(id); return true })
		reason := ""
		if outcome == lost {
			reason = "outro"
		}
		moveOpportunityStage(env.admin, opp.ID, outcome, reason).AssertRedirect("/erp/crm/funil")
		assertContainsText(t, postParty(env.admin, opp.ID, "Parte apresentada após fechamento").AssertStatus(409).Body, "Reabra a oportunidade")
		env.admin.Client().DeleteJSON(conflictPath(opp.ID, fmt.Sprintf("partes-contrarias/%d", partyID))).AssertStatus(409)
		env.admin.Client().Get(conflictPath(opp.ID, "partes-contrarias")).AssertOK().AssertJSONCount("parties", 1)
	}
}

func TestMatchesSecondaryCNPJInReverseScreening(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	contact, opp := openConflictOpportunity(t, env.firm, "Sociedade Rosa dos Ventos")
	mustExecConflict(t, env.firm, `INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
		VALUES (?, ?, ?, '12345678000195'), (?, ?, ?, '11222333000181')`,
		env.firm.Model.ID, contact.ID, contact.Name, env.firm.Model.ID, contact.ID, contact.Name)
	_, other := openConflictOpportunity(t, env.firm, "Empresa Bromélia")
	postParty(env.admin, other.ID, "Nome anterior", "12.345.678/0001-95").AssertOK()
	env.admin.Client().PostJSON(conflictPath(opp.ID, "verificacoes-de-conflito"), nil).AssertOK().AssertJSONPath("report.hits.0.kind", "document")
}

func TestShortNamesOnlyMatchExactly(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	inactiveClient(t, env.firm, "Ana A")
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa atendida")
	postParty(env.admin, opp.ID, "Ana").AssertOK().AssertJSONCount("report.hits", 0)
	postParty(env.admin, opp.ID, "Ana A").AssertOK().AssertJSONPath("report.hits.0.kind", "exact_name")
}

func TestIncompleteScreeningBlocksWinAndAuditsWithoutPartialHits(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t, laraveltest.Env(map[string]string{"CRM_CONFLICT_MAX_CANDIDATES": "1"}))
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa atendida")
	inactiveClient(t, env.firm, "Associação Orquídea")
	inactiveClient(t, env.firm, "Associação Bromélia")
	postParty(env.admin, opp.ID, "Associação Orquídea").AssertOK().AssertJSONPath("report.can_clear", false)
	won := stageByKind(t, env.firm, "won")
	moveOpportunityStage(env.admin, opp.ID, won).AssertStatus(409).
		AssertJSONPath("message", "Verificação de conflitos não concluída.").AssertJSONCount("hits", 0)
	env.firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.Model.ID, "subject_id": opp.ID, "action": "opportunity.conflict_checked"})
	env.firm.Client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.Model.ID, "id": opp.ID, "status": "open"})
}

func TestReassignmentInvalidatesThePreviousLawyersClearanceAuthority(t *testing.T) {
	t.Parallel()
	env := newConflictEnv(t)
	_, opp := openConflictOpportunity(t, env.firm, "Pessoa atendida")
	inactiveClient(t, env.firm, "Associação Camélia")
	for _, m := range []*tests.Member{env.lawyer, env.admin} {
		env.admin.Client().WithoutRedirects().PatchJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d", opp.ID), map[string]any{
			"title": "Atendimento", "practice_area": "outro", "responsible_member_id": m.Membership.ID,
		}).AssertRedirectContains("/erp/crm/contacts/")
		if m == env.lawyer {
			postParty(env.lawyer, opp.ID, "Associação Camélia").AssertOK().AssertJSONPath("report.can_clear", true)
		}
	}
	res := env.admin.Client().PostJSON(conflictPath(opp.ID, "verificacoes-de-conflito"), nil).AssertOK().AssertJSONPath("report.can_clear", true)
	snap := jsonStringProp(t, res, "report.snapshot")
	tests.AssertForbidden(t, postClearance(env.lawyer, opp.ID, snap, conflictJustification))
	env.firm.Client.AssertDatabaseMissing("conflict_clearances", db.Values{"firm_id": env.firm.Model.ID, "opportunity_id": opp.ID, "actor_user_id": env.lawyer.User.ID})
}
