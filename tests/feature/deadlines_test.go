package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

const deadlinesPath = "/erp/juridico/prazos"

// deadlineBody is the form of the rust tests: availability Fri 04/09/2026, 15 business days.
func deadlineBody(caseID, assigneeID int64) map[string]any {
	return map[string]any{
		"legal_case_id": caseID, "title": "Contestação", "kind": "procedural", "trigger_kind": "availability",
		"trigger_date": "2026-09-04", "length": 15, "unit": "business_days", "assignee_id": assigneeID, "soft_offset_days": 2,
	}
}

func storedDeadlines(t testing.TB, w calendarWorld) []models.Deadline {
	t.Helper()

	rows, err := model.Query[models.Deadline]().WhereEq("legal_case_id", w.kase.ID).OrderBy("id").Get(w.firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func TestStoringADeadlineRunsTheEngineAndKeepsTheTrail(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	w.admin.Client().WithoutRedirects().PostJSON(deadlinesPath, deadlineBody(w.kase.ID, w.admin.User.ID)).AssertFound()

	// Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026
	// (Art. 219, Art. 224 §§2º-3º CPC). Soft target: 2 business days before → Fri 25/09/2026.
	rows := storedDeadlines(t, w)
	if len(rows) != 1 {
		t.Fatalf("%d deadlines stored", len(rows))
	}
	got := rows[0]
	wantDate(t, "fatal", got.FatalDeadline, "2026-09-29")
	wantDate(t, "soft", got.SoftDeadline, "2026-09-25")
	wantDate(t, "publication", *got.PublicationDate, "2026-09-08")
	wantDate(t, "availability", *got.AvailabilityDate, "2026-09-04")
	wantTrail(t, got)
	wantLog(t, w, "deadline.created", got.ID)
}

func wantTrail(t testing.TB, d models.Deadline) {
	t.Helper()

	calc := d.Calculation.V
	if *d.CourtRef != "8.26" || *d.Unit != deadlines.BusinessDays || *d.Length != 15 || d.SoftOffsetDays != 2 || calc.RuleVersion != deadlines.RuleVersion || len(calc.Trail) == 0 {
		t.Fatalf("stored %v %v %v %d, calculation %+v", *d.CourtRef, *d.Unit, *d.Length, d.SoftOffsetDays, calc)
	}
	// TJSP 2026 is a seeded, complete court calendar year (#25), so the "not configured" warning is gone.
	if calc.HasWarning("court_calendar_missing") {
		t.Fatalf("warnings = %+v", calc.Warnings)
	}
}

func TestIndexListsOnlyOpenDeadlinesOfTheFirm(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	homeCase, otherCase := home.Case(), other.Case()
	home.Deadline(homeCase.ID, func(d *models.Deadline) { d.Title = "Prazo Aberto A" })
	other.Deadline(otherCase.ID, func(d *models.Deadline) { d.Title = "Prazo Secreto B" })

	staff := tests.AssertInertia(t, home.Staff().Client().Get(deadlinesPath), "Erp/Law/Deadlines/Index", map[string]any{"can_manage": false})
	wantDeadlineTitles(t, staff, "Prazo Aberto A")
	// Filtering by another firm's case never reveals its deadlines.
	admin := tests.AssertInertia(t, home.Admin().Client().Get(fmt.Sprintf("%s?legal_case_id=%d", deadlinesPath, otherCase.ID)), "Erp/Law/Deadlines/Index", map[string]any{"can_manage": true})
	wantDeadlineTitles(t, admin)
	wantDeadlineTitles(t, other.Admin().Client().Get(deadlinesPath), "Prazo Secreto B")
}

func TestCompletingADeadlineNeedsAFiledProofAndLogsIt(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	d := w.firm.Deadline(w.kase.ID)

	w.admin.Client().From(deadlinesPath).
		Post(fmt.Sprintf("/erp/juridico/prazos/%d/conclusao", d.ID), wfForm("proof_matches", "1")).
		AssertInvalid("workflow")
	got, err := model.Find[models.Deadline](w.firm.Client.Context(), d.ID)
	if err != nil || got.CompletedAt != nil {
		t.Fatalf("deadline completed unexpectedly: %+v, %v", got, err)
	}
	assertNoCompletedLogAndOpenTriage(t, w, d.ID)
}

func assertNoCompletedLogAndOpenTriage(t *testing.T, w calendarWorld, deadlineID int64) {
	t.Helper()
	logs, err := model.Query[models.ActivityLog]().WhereEq("action", "deadline.completed").WhereEq("subject_id", deadlineID).Get(w.firm.Client.Context())
	if err != nil || len(logs) != 0 {
		t.Fatalf("unexpected deadline.completed logs: %d, %v", len(logs), err)
	}
	res := w.admin.Client().Get(deadlinesPath).AssertOK()
	if got := res.Prop[[]any]("deadlines"); len(got) != 1 || res.Prop[string]("deadlines.0.workflow_status") != "triage" {
		t.Fatalf("deadlines = %v, status = %q", got, res.Prop[string]("deadlines.0.workflow_status"))
	}
}
