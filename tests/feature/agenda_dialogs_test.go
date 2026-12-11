package feature_test

import (
	"slices"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// The dialogs post JSON with string IDs and "" for blank fields; the redirect
// back is not followed, so the assertions read the stored rows.
func agendaPostBlankTask(t testing.TB, firm *tests.Firm, client *laraveltest.Client) models.Task {
	t.Helper()

	agendaRedirected(t, client.PostJSON("/erp/agenda/tasks", map[string]any{
		"title": "Tarefa sem vínculos", "description": "", "area": "adm", "priority": "normal",
		"assignee_id": "", "due_on": "", "legal_case_id": "",
	}))
	blank := agendaTaskByTitle(t, firm, "Tarefa sem vínculos")
	if blank.AssigneeID != nil || blank.DueOn != nil || blank.LegalCaseID != nil || blank.Description != nil {
		t.Fatalf("blank fields must be stored as NULL: %+v", blank)
	}

	return blank
}

func TestTheTaskDialogJSONPayloadIsAccepted(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	staff, caseA := firm.Staff(), firm.AgendaCase()
	client := agendaWriter(firm.Admin())

	blank := agendaPostBlankTask(t, firm, client)

	agendaRedirected(t, client.PutJSON("/erp/agenda/tasks/"+agendaID(blank.ID), map[string]any{
		"title": "Tarefa com vínculos", "description": "Detalhes", "area": "law", "priority": "high",
		"assignee_id": agendaID(staff.User.ID), "due_on": "2026-12-15", "legal_case_id": agendaID(caseA.ID),
	}))
	agendaWantLinkedTask(t, firm, blank.ID, staff.User.ID, caseA.ID)

	agendaRedirected(t, client.PatchJSON("/erp/agenda/tasks/"+agendaID(blank.ID)+"/status", map[string]any{"status": "in_progress"}))
	if moved, _ := model.Find[models.Task](firm.Client.Context(), blank.ID); moved.Status != "in_progress" {
		t.Fatalf("status %q", moved.Status)
	}
}

func agendaWantLinkedTask(t testing.TB, firm *tests.Firm, taskID, assignee, caseID int64) {
	t.Helper()

	linked, err := model.Find[models.Task](firm.Client.Context(), taskID)
	if err != nil {
		t.Fatal(err)
	}
	if *linked.AssigneeID != assignee || *linked.LegalCaseID != caseID || linked.DueOn.String() != "2026-12-15" {
		t.Fatalf("string IDs must bind: %+v", linked)
	}
}

func agendaDialog(allDay bool, location, responsible, legalCase string) map[string]any {
	return map[string]any{
		"title": "Reunião pelo diálogo", "area": "law", "starts_at": "2026-12-03T09:00", "ends_at": "2026-12-03T10:00",
		"all_day": allDay, "location": location, "responsible_user_id": responsible, "legal_case_id": legalCase, "notes": "",
	}
}

func TestTheAppointmentDialogJSONPayloadIsAccepted(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	staff, caseA := firm.Staff(), firm.AgendaCase()
	client := agendaWriter(firm.Admin())

	agendaRedirected(t, client.PostJSON("/erp/agenda/appointments", agendaDialog(false, "", agendaID(staff.User.ID), agendaID(caseA.ID))))
	row := agendaAppointmentByTitle(t, firm, "Reunião pelo diálogo")
	if *row.ResponsibleUserID != staff.User.ID || *row.LegalCaseID != caseA.ID || row.Location != nil || row.AllDay {
		t.Fatalf("unexpected appointment %+v", row)
	}

	agendaRedirected(t, client.PutJSON("/erp/agenda/appointments/"+agendaID(row.ID), agendaDialog(true, "Sala 1", "", "")))
	updated, err := model.Find[models.Appointment](firm.Client.Context(), row.ID)
	if err != nil || !updated.AllDay || updated.ResponsibleUserID != nil || updated.LegalCaseID != nil {
		t.Fatalf("blank links must clear: %+v (%v)", updated, err)
	}
}

func TestClosedAndArchivedCasesAreNotOfferedForNewLinks(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	open := firm.AgendaCase()
	closed := firm.AgendaCase(func(c *tests.AgendaCase) { c.Status = "closed" })
	archived := firm.AgendaCase(func(c *tests.AgendaCase) { c.Status = "archived" })
	linked := firm.Task(func(r *models.Task) { r.LegalCaseID = &closed.ID })

	res := firm.Admin().Client().Get("/erp/juridico/agenda")
	offered := agendaIDs(agendaProp(t, res, "cases"), "")
	if !slices.Contains(offered, open.ID) || slices.Contains(offered, closed.ID) || slices.Contains(offered, archived.ID) {
		t.Fatalf("only the open case is offered, got %v", offered)
	}
	agendaWantCardTitle(t, agendaProp(t, res, "tasks"), linked.ID, closed.Title)
}

func agendaWantCardTitle(t testing.TB, cards []map[string]any, taskID int64, title string) {
	t.Helper()

	for _, card := range cards {
		if card["id"] == float64(taskID) {
			if card["case_title"] != title {
				t.Fatalf("the card keeps the closed case title %q, got %v", title, card["case_title"])
			}

			return
		}
	}
	t.Fatal("the linked task is not listed")
}
