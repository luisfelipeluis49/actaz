package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/eventtest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestCrmInteractionsAreScopedAndCorrectionsAreAppendOnly(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	foreign := tests.FirmIn(t, env.client)
	foreignAdmin := foreign.Admin()
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Interações")
	foreignContact := foreign.Contact()
	store := fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(store, map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "Private legal summary",
	}).AssertRedirectContains("/erp/crm/contacts/")
	id, _ := db.SelectOne[int64](env.client.Context(), "SELECT id FROM contact_interactions WHERE firm_id = ? AND contact_id = ?", env.firm.ID, contactID)
	assertForeignInteraction404(t, env, foreignAdmin.User, contactID, foreignContact.ID, id, store)
	assertCorrectionAndCiphertext(t, env, contactID, id, store)
}

func assertForeignInteraction404(t *testing.T, env funnelEnv, otherAdmin models.User, contactID, foreignContactID, id int64, store string) {
	t.Helper()
	other := env.client.ActingAs(&otherAdmin)
	other.Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)).AssertNotFound()
	other.PostJSON(store, map[string]any{"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "X"}).AssertNotFound()
	other.PostJSON(store, map[string]any{"summary": false}).AssertNotFound()
	foreignStore := fmt.Sprintf("/erp/crm/contacts/%d/interactions", foreignContactID)
	other.PostJSON(foreignStore, map[string]any{"corrects_interaction_id": id, "summary": false}).AssertNotFound()
	other.PostJSON(foreignStore, map[string]any{"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "X", "corrects_interaction_id": id}).AssertNotFound()
}

func assertCorrectionAndCiphertext(t *testing.T, env funnelEnv, contactID, id int64, store string) {
	t.Helper()
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	corr := map[string]any{"kind": "nota", "direction": "interna", "occurred_at": "2026-12-02T09:00", "summary": "Corrected legal summary", "corrects_interaction_id": id}
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(store, corr).AssertRedirect(detail)
	tests.AssertValidation422(t, env.client.ActingAs(&env.admin).PostJSON(store, corr), "corrects_interaction_id")
	res := tests.Visit(env.client.ActingAs(&env.admin)).Get(detail)
	res.AssertOK().AssertHeader("Cache-Control", "private, no-store").AssertInertiaMatches(func(props *webtest.JSON) {
		props.Equals("interactions.data.0.corrects_interaction_id", id).
			Equals("interactions.data.0.summary", "Corrected legal summary").
			Equals("interactions.data.1.corrected", true).
			Equals("interactions.data.1.summary", "Private legal summary").Etc()
	})
	tests.AssertNoLeak(t, res, "ciphertext_should_not_appear")
	assertExactActivityMetadata(t, env, "contact.interaction_logged", id, map[string]any{"contact_id": float64(contactID), "direction": "interna", "corrects_interaction_id": nil})
	assertInteractionAppendOnlyTriggers(t, env, id)
}

func assertInteractionAppendOnlyTriggers(t *testing.T, env funnelEnv, id int64) {
	t.Helper()
	raw, _ := db.SelectOne[string](env.client.Context(), "SELECT summary FROM contact_interactions WHERE firm_id = ? AND id = ?", env.firm.ID, id)
	if strings.Contains(raw, "Private legal summary") {
		t.Fatal("summary was stored in plaintext")
	}
	for _, stmt := range []string{
		"UPDATE contact_interactions SET direction = 'saida' WHERE firm_id = ? AND id = ?",
		"DELETE FROM contact_interactions WHERE firm_id = ? AND id = ?",
	} {
		if _, err := db.Exec(env.client.Context(), stmt, env.firm.ID, id); err == nil || !strings.Contains(err.Error(), "append-only") {
			t.Fatalf("expected append-only refusal for %s, got %v", stmt, err)
		}
	}
}

func TestCrmInteractionsRejectNonuniqueLocalTimes(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Fuso")
	store := fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID)
	for _, localTime := range []string{"2018-11-04T00:30", "2019-02-16T23:30"} {
		res := env.client.ActingAs(&env.admin).PostJSON(store, map[string]any{
			"kind": "nota", "direction": "interna", "occurred_at": localTime, "summary": "Private legal summary",
		})
		tests.AssertValidation422(t, res, "occurred_at").AssertSee("Escolha um horário que exista e não se repita no fuso de São Paulo.")
	}
	env.client.AssertDatabaseMissing("contact_interactions", db.Values{"firm_id": env.firm.ID, "contact_id": contactID})
}

func TestCrmInteractionsLimitCollaboratorsToAdministrativeWork(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Colaborador")
	store := fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(store, map[string]any{
		"kind": "ligacao", "direction": "saida", "occurred_at": "2026-12-01T23:00", "summary": "Private legal summary",
	}).AssertRedirectContains("/erp/crm/contacts/")
	assertCollaboratorInteractionMatrix(t, env, store)
	assertSupervisedAndCollaboratorViews(t, env, contactID, store)
}

var collaboratorInteractionCases = []struct {
	kind, dir string
	sched, ok bool
}{
	{"ligacao", "entrada", true, false}, {"email", "saida", false, false}, {"reuniao", "saida", true, false},
	{"nota", "interna", false, false}, {"whatsapp", "saida", true, false}, {"ligacao", "saida", true, true},
	{"email", "saida", true, true}, {"agendamento", "interna", false, true}, {"documentos", "entrada", false, true},
}

func assertCollaboratorInteractionMatrix(t *testing.T, env funnelEnv, store string) {
	t.Helper()
	for _, tc := range collaboratorInteractionCases {
		res := env.client.ActingAs(&env.collaborator).WithoutRedirects().PostJSON(store, map[string]any{
			"kind": tc.kind, "direction": tc.dir, "for_scheduling": tc.sched, "occurred_at": "2026-12-01T22:00", "summary": "Administrative summary",
		})
		if tc.ok {
			res.AssertRedirectContains("/erp/crm/contacts/")
		} else {
			tests.AssertValidation422(t, res, "kind")
		}
	}
}

func assertSupervisedAndCollaboratorViews(t *testing.T, env funnelEnv, contactID int64, store string) {
	t.Helper()
	sup, _ := seedSupervisedMember(t, env.client, env.firm.ID)
	tests.AssertValidation422(t, env.client.ActingAs(&sup).PostJSON(store, map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "Sem vínculo",
	}), "opportunity_id")
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	res := tests.Visit(env.client.ActingAs(&env.collaborator)).Get(detail)
	tests.AssertInertia(t, res, "Erp/Crm/ContactDetail", map[string]any{
		"interactions.data.0.kind": "ligacao", "interactions.data.1.summary": "Administrative summary",
	})
	tests.AssertNoLeak(t, res, "Private legal summary")
	firstID, _ := db.SelectOne[int64](env.client.Context(), "SELECT min(id) FROM contact_interactions WHERE firm_id = ? AND contact_id = ?", env.firm.ID, contactID)
	env.client.ActingAs(&env.collaborator).PostJSON(store, map[string]any{
		"kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T23:00", "summary": "X", "corrects_interaction_id": firstID,
	}).AssertNotFound()
	tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&sup)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"can_log_interactions": false})
}

func TestCrmInteractionsPaginateAndSignalInboundReplies(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Paginação")
	enc, _ := crypt.From(env.client.Context())
	summary, _ := enc.Encrypt("Older entry")
	oldestID, _ := db.SelectOne[int64](env.client.Context(), `INSERT INTO contact_interactions
		(firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
		SELECT ?, ?, ?, 'nota', 'interna', '2026-12-01T00:00:00Z', ? FROM generate_series(1, 20) RETURNING id`,
		env.firm.ID, contactID, env.admin.ID, summary)
	assertInboundDispatchAndPagination(t, env, contactID, oldestID)
}

func assertInboundDispatchAndPagination(t *testing.T, env funnelEnv, contactID, oldestID int64) {
	t.Helper()
	fake := eventtest.New(env.client, eventtest.Only(events.ContactInteractionLogged{}))
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{
		"kind": "email", "direction": "entrada", "occurred_at": "2026-12-01T23:00", "summary": "Inbound reply",
	}).AssertRedirect(detail)
	fake.AssertDispatchedTimes[events.ContactInteractionLogged](1)
	fake.AssertDispatched(func(e events.ContactInteractionLogged) bool {
		return e.FirmID == env.firm.ID && e.ContactID == contactID && e.Direction == "entrada" && e.CorrectsInteractionID == nil
	})
	tests.Visit(env.client.ActingAs(&env.admin)).Get(detail).AssertInertiaMatches(func(props *webtest.JSON) {
		props.Equals("interactions.data.0.direction", "entrada").Count("interactions.data", 20).Etc()
	})
	tests.Visit(env.client.ActingAs(&env.admin)).Get(detail + "?page=2").AssertInertiaMatches(func(props *webtest.JSON) {
		props.Equals("interactions.data.0.id", oldestID).Equals("interactions.next_page_url", nil).Count("interactions.data", 1).Etc()
	})
}
