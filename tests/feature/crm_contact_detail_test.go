package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func seedSupervisedMember(t *testing.T, client *laraveltest.Client, firmID int64) (models.User, int64) {
	t.Helper()
	u := userByEmail(t, client, "supervisionado@gammarogoncalves.com.br")
	mid, _ := db.SelectOne[int64](client.Context(), "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ?", firmID, u.ID)
	return u, mid
}

func TestLegalTriageFieldsAreRestrictedToLawyerProfiles(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	sup, _ := seedSupervisedMember(t, env.client, env.firm.ID)
	collab := env.client.ActingAs(&env.collaborator)
	tests.AssertInertia(t, tests.Visit(collab).Get("/erp/crm/triagem"), "Erp/Crm/Triage", map[string]any{"legal_triage": false})
	collab.WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{
		"name": "Ana", "email": "ana@example.com", "subject": "Assunto restrito",
		"description": "Descrição restrita", "service_sensitive_data": true,
	}).AssertRedirect("/erp/crm/contacts")
	env.client.AssertDatabaseHas("contacts", db.Values{"firm_id": env.firm.ID, "name": "Ana", "subject": nil, "description": nil, "legal_basis": "lgpd_7_v"})
	env.client.AssertDatabaseMissing("contact_consents", db.Values{"firm_id": env.firm.ID})
	tests.AssertForbidden(t, env.client.ActingAs(&sup).Get("/erp/crm/triagem"))
	tests.AssertForbidden(t, env.client.ActingAs(&sup).PostJSON("/erp/crm/contacts", map[string]any{"name": "Ana"}))
}

func TestConsentRevocationPreservesGrantAndIsFirmScoped(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	foreignAdmin := tests.FirmIn(t, env.client).Admin()
	contactID := seedConsentAndInteractionContact(t, env)
	sup, _ := seedSupervisedMember(t, env.client, env.firm.ID)
	path := fmt.Sprintf("/erp/crm/contacts/%d/consents/service_sensitive_data", contactID)
	env.client.ActingAs(&foreignAdmin.User).Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)).AssertNotFound()
	tests.AssertForbidden(t, env.client.ActingAs(&sup).DeleteJSON(path))
	env.client.ActingAs(&foreignAdmin.User).DeleteJSON(path).AssertNotFound()
	assertCollaboratorRevokeClearsAndReplaysFail(t, env, contactID, path)
	assertConsentAppendOnlyTriggers(t, env, contactID)
}

func seedConsentAndInteractionContact(t *testing.T, env funnelEnv) int64 {
	t.Helper()
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{
		"name": "Ana", "email": "ana@example.com", "subject": "Consulta", "description": "Descrição",
		"channel": "telefone", "service_sensitive_data": true, "newsletter": true, "consent_text_version": "2026-12-04.v1",
	}).AssertRedirect("/erp/crm/contacts")
	c, _ := model.Query[models.Contact]().WhereEq("firm_id", env.firm.ID).WhereEq("email", "ana@example.com").First(env.client.Context())
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", c.ID), map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "Private legal summary",
	}).AssertRedirectContains("/erp/crm/contacts/")
	return c.ID
}

func assertCollaboratorRevokeClearsAndReplaysFail(t *testing.T, env funnelEnv, contactID int64, path string) {
	t.Helper()
	res := tests.Visit(env.client.ActingAs(&env.collaborator)).DeleteJSON(path)
	if !strings.Contains(res.Body, `"clearHistory":true`) {
		t.Fatalf("expected clearHistory on consent revoke redirect, body=%s", res.Body)
	}
	env.client.ActingAs(&env.collaborator).WithoutRedirects().DeleteJSON(path).AssertRedirectContains("/erp/crm/contacts/")
	env.client.AssertDatabaseHas("contact_interactions", db.Values{"firm_id": env.firm.ID, "contact_id": contactID, "summary": nil, "kind": "nota"})
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": contactID, "status": "revoked", "disposition": "cleared"})
	env.client.AssertDatabaseCount("contact_consents", 3)
	env.client.AssertDatabaseHas("contacts", db.Values{"id": contactID, "description": nil, "subject": nil})
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.admin)).Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)),
		"Erp/Crm/ContactDetail", map[string]any{"consents.0.status": "revoked", "consents.1.status": "active"})
}

func assertConsentAppendOnlyTriggers(t *testing.T, env funnelEnv, contactID int64) {
	t.Helper()
	_, _ = db.Exec(env.client.Context(), "UPDATE contacts SET contact_type = 'client' WHERE id = ?", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID), map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "Private legal summary",
	}).AssertRedirectContains("/erp/crm/contacts/")
	if _, err := db.Exec(env.client.Context(), "UPDATE contact_consents SET text_version = 'edited' WHERE firm_id = ? AND contact_id = ?", env.firm.ID, contactID); err == nil || !strings.Contains(err.Error(), "append-only") {
		t.Fatalf("expected append-only error, got %v", err)
	}
	tests.Visit(env.client.ActingAs(&env.admin)).Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)).AssertInertiaMatches(func(props *webtest.JSON) {
		props.Equals("interactions.data.0.summary", "Private legal summary").Equals("interactions.data.1.summary", nil).Etc()
	})
}

func TestSensitiveConsentRevocationRetainsTextForClientsAndCaseContacts(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	won := funnelStageID(t, env.client, env.firm.ID, "Ganho")
	for _, tc := range []struct {
		name      string
		converted bool
	}{{"Converted client", true}, {"Case-linked lead", false}} {
		contactID, oppID := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, tc.name)
		if tc.converted {
			moveFunnelCard(t, env.client, env.admin, oppID, won, nil)
		} else {
			tests.Insert(t, env.client, &models.LegalCase{FirmID: env.firm.ID, ContactID: &contactID, Title: "Caso"})
		}
		assertRetainedConsentAndText(t, env, contactID)
	}
}

func assertRetainedConsentAndText(t *testing.T, env funnelEnv, contactID int64) {
	t.Helper()
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "Private legal summary",
	}).AssertRedirect(detail)
	revokeSensitiveConsent(t, env.client, env.admin, contactID)
	env.client.AssertDatabaseHas("contact_consents", db.Values{"firm_id": env.firm.ID, "contact_id": contactID, "status": "revoked", "disposition": "retained_art_11_ii_d"})
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.admin)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{
		"subject": "Consulta", "description": "Descrição", "interactions.data.0.summary": "Private legal summary",
	})
}

func TestCrmEncryptsHistoryOnSensitivePagesAndClearsItOnLogout(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Histórico")
	for _, path := range []string{"/erp/crm/triagem", fmt.Sprintf("/erp/crm/contacts/%d", contactID)} {
		res := tests.Visit(env.client.ActingAs(&env.admin)).Get(path)
		res.AssertOK().AssertHeaderContains("Cache-Control", "no-store")
		if !strings.Contains(res.Body, `"encryptHistory":true`) {
			t.Fatalf("%s missing encryptHistory: %s", path, res.Body)
		}
	}
	logout := tests.Visit(env.client.ActingAs(&env.admin)).PostJSON("/logout", map[string]any{})
	logout.AssertOK()
	if !strings.Contains(logout.Body, `"clearHistory":true`) {
		t.Fatalf("logout missing clearHistory: %s", logout.Body)
	}
}

func TestAssistantCanTriageAndLogInteractionsOnAssignedMatterOnly(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, oppID := funnelIntakeWithConsent(t, env.client, env.firm.ID, env.admin, "Supervisionada")
	sup, supMemberID := seedSupervisedMember(t, env.client, env.firm.ID)
	peer := (&tests.Firm{T: t, Client: env.client, Model: env.firm}).Supervised()
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	triagePath := fmt.Sprintf("/erp/crm/oportunidades/%d/triagem", oppID)
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&sup)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": nil})
	tests.AssertForbidden(t, env.client.ActingAs(&sup).PatchJSON(triagePath, map[string]any{"subject": "Bloqueada"}))
	supervisorID, _ := db.SelectOne[int64](env.client.Context(), "SELECT supervisor_membership_id FROM firm_user WHERE id = ?", supMemberID)
	if _, err := db.Exec(env.client.Context(), "UPDATE opportunities SET responsible_member_id = ?, assistant_membership_id = ? WHERE firm_id = ? AND id = ?",
		supervisorID, supMemberID, env.firm.ID, oppID); err != nil {
		t.Fatal(err)
	}
	assertAssignedAssistantAllowedAndPeerDenied(t, env, sup, peer.User, contactID, oppID, detail, triagePath)
}

func assertAssignedAssistantAllowedAndPeerDenied(t *testing.T, env funnelEnv, sup, peer models.User, contactID, oppID int64, detail, triagePath string) {
	t.Helper()
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&sup)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": "Consulta"})
	env.client.ActingAs(&sup).WithoutRedirects().PatchJSON(triagePath, map[string]any{"subject": "Triagem atualizada", "description": "Descrição de teste"}).AssertRedirect(detail)
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&sup)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": "Triagem atualizada"})
	env.client.ActingAs(&sup).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{
		"opportunity_id": oppID, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Interação supervisionada",
	}).AssertRedirect(detail)
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&peer)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": nil})
	tests.AssertForbidden(t, env.client.ActingAs(&peer).PatchJSON(triagePath, map[string]any{"subject": "Invadido"}))
	tests.AssertForbidden(t, env.client.ActingAs(&peer).PostJSON(detail+"/interactions", map[string]any{
		"opportunity_id": oppID, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Não deveria",
	}))
}
