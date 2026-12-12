package feature_test

import (
	"fmt"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const previewTail = "&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days"

func previewPath(caseID int64) string {
	return fmt.Sprintf("%s/calculo?legal_case_id=%d%s", deadlinesPath, caseID, previewTail)
}

func TestGuestsAndUsersWithoutPermissionAreRejected(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	tests.AssertUnauthenticated(t, w.firm.Guest().Get(deadlinesPath))
	// The collaborator has law.cases.view but not law.cases.manage.
	staff := w.firm.Staff().Client()
	tests.AssertForbidden(t, staff.Get(deadlinesPath+"/novo"))
	tests.AssertForbidden(t, tests.JSON(staff).PostJSON(deadlinesPath, deadlineBody(w.kase.ID, w.admin.User.ID)))
	tests.AssertForbidden(t, tests.JSON(staff).Get(previewPath(w.kase.ID)))
	if rows := storedDeadlines(t, w); len(rows) != 0 {
		t.Fatalf("%d deadlines stored by a forbidden member", len(rows))
	}
}

func TestAnotherFirmsCasesAndDeadlinesAreNotFound(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	foreign := tests.NewFirm(t).Case()
	client := tests.JSON(w.admin.Client())
	client.PostJSON(deadlinesPath, deadlineBody(foreign.ID, w.admin.User.ID)).AssertNotFound()
	client.Get(previewPath(foreign.ID)).AssertNotFound()
	if rows := storedDeadlines(t, w); len(rows) != 0 {
		t.Fatalf("%d deadlines stored on a foreign case", len(rows))
	}
}

func TestAssigneeMustBelongToTheFirm(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	stranger := tests.NewFirm(t).Admin()
	res := tests.JSON(w.admin.Client()).PostJSON(deadlinesPath, deadlineBody(w.kase.ID, stranger.User.ID))
	tests.AssertValidation422(t, res, "assignee_id")
	if rows := storedDeadlines(t, w); len(rows) != 0 {
		t.Fatalf("%d deadlines stored for a stranger", len(rows))
	}
}

func TestInvalidRuleCombinationsReturnFieldErrors(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	for field, change := range map[string]func(map[string]any){
		// Art. 219 CPC: procedural deadlines are counted in business days.
		"unit":      func(b map[string]any) { b["unit"] = "days" },
		"title":     func(b map[string]any) { delete(b, "title") },
		"court_ref": func(b map[string]any) { b["court_ref"] = "TJSP" },
	} {
		body := deadlineBody(w.kase.ID, w.admin.User.ID)
		change(body)
		tests.AssertValidation422(t, client.PostJSON(deadlinesPath, body), field)
	}
	if rows := storedDeadlines(t, w); len(rows) != 0 {
		t.Fatalf("%d deadlines stored from invalid forms", len(rows))
	}
}

func TestPreviewReturnsTheCalculationWithoutStoring(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	// Publication Fri 06/03/2026 → Mon 9 … Fri 13/03 (5 business days, Art. 224 §3º CPC).
	res := client.Get(previewPath(w.kase.ID) + "&soft_offset_days=2")
	res.AssertJSONPath("ready", true).AssertJSONPath("court_ref", "8.26")
	res.AssertJSONPath("calculation.fatal_date", "2026-03-13").AssertJSONPath("calculation.soft_date", "2026-03-11")
	client.Get(fmt.Sprintf("%s/calculo?legal_case_id=%d", deadlinesPath, w.kase.ID)).AssertJSONPath("ready", false)
	if rows := storedDeadlines(t, w); len(rows) != 0 {
		t.Fatalf("a preview stored %d deadlines", len(rows))
	}
}

func TestCreateFormOffersOnlyTheFirmsCasesThatAreNotClosed(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	// #23 statuses: active, suspended, closed, archived.
	w.firm.Case(func(c *models.LegalCase) { c.Title, c.Status = "Processo Encerrado", "closed" })
	w.firm.Case(func(c *models.LegalCase) { c.Title, c.Status = "Processo Arquivado", "archived" })
	res := tests.AssertInertia(t, w.admin.Client().Get(deadlinesPath+"/novo"), "Erp/Law/Deadlines/Create", map[string]any{
		"cases.0.title": "Ação de Cobrança A", "cases.0.court_ref": "8.26",
	})
	if got := len(res.Prop[[]any]("cases")); got != 1 {
		t.Fatalf("%d cases offered, want 1", got)
	}
}

func TestThePageJSONPayloadIsAccepted(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	// Exactly what Create.tsx sends through useForm + transform (Inertia posts JSON).
	body := map[string]any{
		"legal_case_id": w.kase.ID, "title": "Réplica", "kind": "substantive", "trigger_kind": "manual",
		"trigger_date": "2027-01-31", "length": 1, "unit": "months", "doubled_reason": nil, "assignee_id": nil,
		"court_ref": nil, "soft_offset_days": 2,
	}
	w.admin.Client().WithoutRedirects().PostJSON(deadlinesPath, body).AssertFound()
	// Código Civil, Art. 132 §3º: 31/01/2027 + 1 month → no 31/02 → 01/03/2027.
	rows := storedDeadlines(t, w)
	if len(rows) != 1 || rows[0].Kind != "substantive" || rows[0].Title != "Réplica" {
		t.Fatalf("stored %+v", rows)
	}
	wantDate(t, "fatal", rows[0].FatalDeadline, "2027-03-01")
}
