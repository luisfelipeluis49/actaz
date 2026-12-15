package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const conflictJustification = "Revisão ética concluída com justificativa registrada."

type conflictActorEnv struct {
	firm         *tests.Firm
	admin        *tests.Member
	lawyer       *tests.Member
	collaborator *tests.Member
}

func newConflictEnv(t *testing.T, with ...laraveltest.Option) conflictActorEnv {
	t.Helper()
	firm := tests.NewFirm(t, with...)

	return conflictActorEnv{
		firm:         firm,
		admin:        firm.Admin(),
		lawyer:       firm.Lawyer(),
		collaborator: firm.Staff(),
	}
}

func conflictPath(oppID int64, segment string) string {
	return fmt.Sprintf("/erp/crm/funil/oportunidades/%d/%s", oppID, segment)
}

func openConflictOpportunity(t *testing.T, firm *tests.Firm, name string) (models.Contact, models.Opportunity) {
	t.Helper()
	contact := firm.Contact(func(c *models.Contact) { c.Name = name })
	opp := firm.Opportunity(contact)

	return contact, opp
}

func inactiveClient(t *testing.T, firm *tests.Firm, name string) models.Contact {
	t.Helper()

	return firm.Contact(func(c *models.Contact) {
		c.Name = name
		c.ContactType = models.ContactClient
		c.Status = models.ContactStatus("inactive")
	})
}

func stageByKind(t *testing.T, firm *tests.Firm, kind string) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](firm.Client.Context(),
		"SELECT id FROM funnel_stages WHERE firm_id = ? AND kind = ? ORDER BY position LIMIT 1", firm.Model.ID, kind)
	if err != nil {
		t.Fatal(err)
	}

	return id
}

func postParty(m *tests.Member, oppID int64, name string, doc ...string) *webtest.Response {
	body := map[string]any{"party_name": name}
	if len(doc) > 0 && doc[0] != "" {
		body["document"] = doc[0]
	}

	return m.Client().PostJSON(conflictPath(oppID, "partes-contrarias"), body)
}

func postClearance(m *tests.Member, oppID int64, snapshot, just string) *webtest.Response {
	return m.Client().PostJSON(conflictPath(oppID, "liberacoes-de-conflito"), map[string]any{
		"snapshot": snapshot, "justification": just,
	})
}

func moveOpportunityStage(m *tests.Member, oppID, stageID int64, lossReason ...string) *webtest.Response {
	body := map[string]any{"stage_id": stageID}
	if len(lossReason) > 0 && lossReason[0] != "" {
		body["loss_reason"] = lossReason[0]
	}

	return m.Client().PatchJSON(conflictPath(oppID, "etapa"), body)
}

func sealCaseWithOpponent(t *testing.T, firm *tests.Firm, actor *tests.Member, partyName string) models.LegalCase {
	t.Helper()
	c := firm.Case(func(lc *models.LegalCase) { lc.OpposingParty = &partyName })
	title := "Título protegido"
	text := models.CaseText{Title: title, OpposingParty: &partyName}
	_ = actor
	if err := sealText(firm.Client.Context(), &c, text); err != nil {
		t.Fatal(err)
	}

	return c
}

func jsonStringProp(t *testing.T, res *webtest.Response, path string) string {
	t.Helper()
	var val string
	res.AssertJSONPathWhere(path, func(s string) bool {
		val = s
		return true
	})

	return val
}

func assertContainsText(t *testing.T, body, substr string) {
	t.Helper()
	if !strings.Contains(body, substr) {
		t.Fatalf("expected body to contain %q, got %s", substr, body)
	}
}

func mustExecConflict(t *testing.T, firm *tests.Firm, query string, args ...any) {
	t.Helper()
	if _, err := db.Exec(firm.Client.Context(), query, args...); err != nil {
		t.Fatal(err)
	}
}
