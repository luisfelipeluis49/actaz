package feature_test

import (
	"net/url"
	"slices"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// agendaForeignRecords are what another firm owns and this firm must never see.
type agendaForeignRecords struct{ task, appointment, caseID, deadline, member int64 }

func newAgendaForeignRecords(t *testing.T, theirs *tests.Firm) agendaForeignRecords {
	task := theirs.Task(func(r *models.Task) { r.DueOn = agendaDayPtr(t, "2026-12-03") })
	appointment := theirs.Appointment(func(r *models.Appointment) {
		r.StartsAt, r.EndsAt = agendaUTC(t, "2026-12-03T13:00:00Z"), agendaUTC(t, "2026-12-03T14:00:00Z")
	})
	caseB := theirs.AgendaCase()
	deadline := theirs.AgendaDeadline(caseB.ID, agendaDay(t, "2026-12-02"), agendaDay(t, "2026-12-04"), nil)

	return agendaForeignRecords{task.ID, appointment.ID, caseB.ID, deadline.ID, theirs.Admin().User.ID}
}

// agendaWantUniform404 asks for another firm's record and for a missing ID: the answers must be identical.
func agendaWantUniform404(t testing.TB, foreign, missing *webtest.Response) {
	t.Helper()

	tests.AssertNotFound(t, foreign, missing)
}

func TestAnotherFirmsTasksAndAppointmentsReturn404AndAreNeverListed(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	admin, other := mine.Admin(), newAgendaForeignRecords(t, theirs)

	agendaWantForeign404s(t, tests.JSON(mine.ActingAs(admin)), other)
	mine.Client.AssertDatabaseHas("tasks", db.Values{"id": other.task, "status": "todo"})
	mine.Client.AssertDatabaseHas("appointments", db.Values{"id": other.appointment})
	for _, view := range []string{"board", "week", "list"} {
		agendaWantNothingForeign(t, admin.Client().Get("/erp/juridico/agenda?area=all&view="+view+"&week=2026-12-03&from=2026-12-01&to=2026-12-31"), other)
	}
}

func agendaWantForeign404s(t testing.TB, client *laraveltest.Client, other agendaForeignRecords) {
	t.Helper()

	task, appt, missing := "/erp/agenda/tasks/", "/erp/agenda/appointments/", agendaID(other.task+100000)
	taskForm := map[string]any{"title": "Sequestro", "area": "law", "priority": "normal"}
	apptForm := map[string]any{"title": "Sequestro", "area": "law", "starts_at": "2026-12-03T10:00", "ends_at": "2026-12-03T11:00"}
	done := map[string]any{"status": "done"}

	agendaWantUniform404(t, client.PutJSON(task+agendaID(other.task), taskForm), client.PutJSON(task+missing, taskForm))
	agendaWantUniform404(t, client.PatchJSON(task+agendaID(other.task)+"/status", done), client.PatchJSON(task+missing+"/status", done))
	agendaWantUniform404(t, client.DeleteJSON(task+agendaID(other.task)), client.DeleteJSON(task+missing))
	agendaWantUniform404(t, client.PutJSON(appt+agendaID(other.appointment), apptForm), client.PutJSON(appt+missing, apptForm))
	agendaWantUniform404(t, client.DeleteJSON(appt+agendaID(other.appointment)), client.DeleteJSON(appt+missing))
}

func agendaWantNothingForeign(t testing.TB, res *webtest.Response, other agendaForeignRecords) {
	t.Helper()

	res.AssertInertia("Erp/Agenda/Index")
	items := agendaProp(t, res, "items")
	agendaNeither(t, agendaIDs(agendaProp(t, res, "tasks"), ""), other.task, "tasks")
	agendaNeither(t, agendaIDs(items, "task"), other.task, "task items")
	agendaNeither(t, agendaIDs(items, "appointment"), other.appointment, "appointment items")
	agendaNeither(t, agendaIDs(items, "deadline"), other.deadline, "deadline items")
	agendaNeither(t, agendaIDs(agendaProp(t, res, "cases"), ""), other.caseID, "cases")
	agendaNeither(t, agendaIDs(agendaProp(t, res, "members"), ""), other.member, "members")
}

func agendaNeither(t testing.TB, ids []int64, other int64, what string) {
	t.Helper()

	if slices.Contains(ids, other) {
		t.Fatalf("%s lists another firm's record %d", what, other)
	}
}

// agendaMergedFixture is one firm with a task, an appointment and two deadlines on a case, all in the first week of December 2026.
type agendaMergedFixture struct {
	client                                         *laraveltest.Client
	task, appointment, deadline, completedDeadline int64
}

func newAgendaMergedFixture(t *testing.T) agendaMergedFixture {
	firm := tests.NewFirm(t)
	caseA := firm.AgendaCase()
	task := firm.Task(func(r *models.Task) { r.DueOn = agendaDayPtr(t, "2026-12-04") })
	appointment := firm.Appointment(func(r *models.Appointment) {
		r.StartsAt, r.EndsAt = agendaUTC(t, "2026-12-02T13:00:00Z"), agendaUTC(t, "2026-12-02T14:00:00Z")
	})
	done := time.Now().UTC()
	open := firm.AgendaDeadline(caseA.ID, agendaDay(t, "2026-12-01"), agendaDay(t, "2026-12-03"), nil)
	completed := firm.AgendaDeadline(caseA.ID, agendaDay(t, "2026-12-01"), agendaDay(t, "2026-12-03"), &done)

	return agendaMergedFixture{firm.Staff().Client(), task.ID, appointment.ID, open.ID, completed.ID}
}

func TestTheAgendaMergesAppointmentsTaskDueDatesAndDeadlineDates(t *testing.T) {
	t.Parallel()

	fx := newAgendaMergedFixture(t)
	res := fx.client.Get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
	res.AssertProp("filters.view", "list")
	items := agendaProp(t, res, "items")

	agendaWantSorted(t, items)
	agendaWantIDs(t, agendaIDs(items, "task"), fx.task)
	agendaWantIDs(t, agendaIDs(items, "appointment"), fx.appointment)
	agendaWantIDs(t, agendaIDs(items, "deadline"), fx.deadline, fx.deadline)
	agendaNeither(t, agendaIDs(items, "deadline"), fx.completedDeadline, "deadline items")
	if !agendaHasDeadline(items, "soft", "2026-12-01") || !agendaHasDeadline(items, "fatal", "2026-12-03") {
		t.Fatalf("both dates of the deadline must show: %v", items)
	}
	agendaWantEmptyCRM(t, fx.client)
}

func agendaWantEmptyCRM(t testing.TB, client *laraveltest.Client) {
	t.Helper()

	crm := agendaProp(t, client.Get("/erp/crm/agenda?view=list&from=2026-12-01&to=2026-12-07"), "items")
	if len(crm) != 0 {
		t.Fatalf("the CRM area has no law items, got %v", crm)
	}
}

func agendaWantSorted(t testing.TB, items []map[string]any) {
	t.Helper()

	for i := 1; i < len(items); i++ {
		if items[i-1]["date"].(string) > items[i]["date"].(string) {
			t.Fatalf("items are not sorted by date: %v", items)
		}
	}
}

func agendaWantIDs(t testing.TB, got []int64, want ...int64) {
	t.Helper()

	if len(got) != len(want) {
		t.Fatalf("got IDs %v, want %v", got, want)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("got IDs %v, want %v", got, want)
		}
	}
}

func agendaHasDeadline(items []map[string]any, which, at string) bool {
	for _, item := range items {
		if item["kind"] == "deadline" && item["deadline_date"] == which && item["date"] == at {
			return true
		}
	}

	return false
}

func TestUsersWithoutCaseAccessCannotLinkCasesOrSeeCaseLinkedItems(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	noCases := firm.UserWith(agendaNoCasesKeys()...)
	caseA := firm.AgendaCase()
	linked := firm.Task(func(r *models.Task) { r.LegalCaseID, r.DueOn = &caseA.ID, agendaDayPtr(t, "2026-12-03") })
	unlinked := firm.Task(func(r *models.Task) { r.DueOn = agendaDayPtr(t, "2026-12-03") })
	firm.AgendaDeadline(caseA.ID, agendaDay(t, "2026-12-02"), agendaDay(t, "2026-12-03"), nil)

	res := noCases.Client().Get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
	agendaWantBlindToCases(t, res, linked.ID, unlinked.ID)

	json := tests.JSON(firm.ActingAs(noCases))
	tests.AssertValidation422(t, json.PostJSON("/erp/agenda/tasks",
		agendaTaskBody(map[string]any{"title": "Vincular processo", "legal_case_id": caseA.ID})), "legal_case_id")
	json.PatchJSON("/erp/agenda/tasks/"+agendaID(linked.ID)+"/status", map[string]any{"status": "done"}).AssertNotFound()
	agendaRedirected(t, agendaWriter(noCases).Patch("/erp/agenda/tasks/"+agendaID(unlinked.ID)+"/status", url.Values{"status": {"done"}}))
}

func agendaWantBlindToCases(t testing.TB, res *webtest.Response, linked, unlinked int64) {
	t.Helper()

	res.AssertProp("permissions.can_view_cases", false)
	if cases := agendaProp(t, res, "cases"); len(cases) != 0 {
		t.Fatalf("no cases are offered, got %v", cases)
	}
	tasks := agendaIDs(agendaProp(t, res, "tasks"), "")
	if !slices.Contains(tasks, unlinked) || slices.Contains(tasks, linked) {
		t.Fatalf("only the unlinked task is listed, got %v", tasks)
	}
	items := agendaProp(t, res, "items")
	agendaWantIDs(t, agendaIDs(items, "task"), unlinked)
	agendaWantIDs(t, agendaIDs(items, "deadline"))
}
