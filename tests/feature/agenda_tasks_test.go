package feature_test

import (
	"net/url"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func agendaID(value int64) string { return strconv.FormatInt(value, 10) }

// agendaWriter is a member's client that does not follow the redirect back.
func agendaWriter(m *tests.Member) *laraveltest.Client { return m.Client().WithoutRedirects() }

func agendaRedirected(t testing.TB, res *webtest.Response) *webtest.Response {
	t.Helper()

	if res.Status != 302 && res.Status != 303 {
		t.Fatalf("want a redirect, got %d: %s", res.Status, res.Body)
	}

	return res
}

func agendaTaskByTitle(t testing.TB, firm *tests.Firm, title string) models.Task {
	t.Helper()

	task, err := model.Query[models.Task]().WhereEq("title", title).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("task %q not created: %v", title, err)
	}

	return task
}

func TestMembersCreateTasksInTheirFirmAndTheCreationIsLogged(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	staff, admin := firm.Staff(), firm.Admin()
	caseA := firm.AgendaCase()

	agendaRedirected(t, agendaWriter(staff).Post("/erp/agenda/tasks", url.Values{
		"title": {"Protocolar petição inicial"}, "description": {"Conferir documentos"}, "area": {"law"},
		"priority": {"high"}, "assignee_id": {agendaID(admin.User.ID)}, "due_on": {"2026-12-15"}, "legal_case_id": {agendaID(caseA.ID)},
	}))

	task := agendaTaskByTitle(t, firm, "Protocolar petição inicial")
	agendaWantCreatedTask(t, task, firm.Model.ID, staff.User.ID, admin.User.ID, caseA.ID)
	firm.Client.AssertDatabaseHas("activity_log", db.Values{
		"firm_id": firm.Model.ID, "user_id": staff.User.ID, "action": "task.created", "subject_type": "Task", "subject_id": task.ID,
	})
}

func agendaWantCreatedTask(t testing.TB, task models.Task, firmID, creator, assignee, caseID int64) {
	t.Helper()

	if task.FirmID != firmID || task.Status != "todo" || task.Priority != "high" {
		t.Fatalf("unexpected task %+v", task)
	}
	if *task.AssigneeID != assignee || *task.LegalCaseID != caseID || *task.CreatedByID != creator {
		t.Fatalf("unexpected links %+v", task)
	}
	if task.DueOn == nil || task.DueOn.String() != "2026-12-15" {
		t.Fatalf("due date %v", task.DueOn)
	}
}

func TestTaskValidationErrorsAreInPortuguese(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	res := tests.JSON(firm.ActingAs(firm.Admin())).PostJSON("/erp/agenda/tasks",
		map[string]any{"title": "", "area": "marketing", "priority": "urgent"})

	tests.AssertValidation422(t, res, "title")
	res.AssertInvalidMessage("title", "Informe o título da tarefa.").
		AssertInvalidMessage("area", "Selecione uma área válida.").
		AssertInvalidMessage("priority", "Selecione uma prioridade válida.")
}

func agendaTaskBody(extra map[string]any) map[string]any {
	body := map[string]any{"title": "Tarefa invasora", "area": "law", "priority": "normal"}
	for key, value := range extra {
		body[key] = value
	}

	return body
}

func TestTasksRejectACaseOrAssigneeFromAnotherFirm(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	caseB, adminB := theirs.AgendaCase(), theirs.Admin()
	client := tests.JSON(mine.ActingAs(mine.Admin()))

	foreignCase := client.PostJSON("/erp/agenda/tasks", agendaTaskBody(map[string]any{"legal_case_id": caseB.ID}))
	tests.AssertValidation422(t, foreignCase, "legal_case_id")
	foreignMember := client.PostJSON("/erp/agenda/tasks", agendaTaskBody(map[string]any{"assignee_id": adminB.User.ID}))
	tests.AssertValidation422(t, foreignMember, "assignee_id")

	mine.Client.AssertDatabaseMissing("tasks", db.Values{"title": "Tarefa invasora"})
}

func TestMembersWithoutAgendaManageCannotWrite(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	viewer := firm.UserWith(agendaViewerKeys()...)
	task, appointment := firm.Task(), firm.Appointment()
	client := viewer.Client()

	client.Get("/erp/juridico/agenda").AssertOK().AssertProp("permissions.can_manage", false)
	client.Post("/erp/agenda/tasks", url.Values{"title": {"Sem permissão"}, "area": {"law"}, "priority": {"normal"}}).AssertForbidden()
	client.Patch("/erp/agenda/tasks/"+agendaID(task.ID)+"/status", url.Values{"status": {"done"}}).AssertForbidden()
	client.Delete("/erp/agenda/appointments/" + agendaID(appointment.ID)).AssertForbidden()

	firm.Client.AssertDatabaseMissing("tasks", db.Values{"title": "Sem permissão"})
	firm.Client.AssertDatabaseHas("tasks", db.Values{"id": task.ID, "status": "todo"})
}

func TestUpdatingAndDeletingATaskAreLogged(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, staff := firm.Admin(), firm.Staff()
	task := firm.Task(func(r *models.Task) { r.Title = "Ligar para cliente" })
	client := agendaWriter(admin)

	agendaRedirected(t, client.Put("/erp/agenda/tasks/"+agendaID(task.ID), url.Values{
		"title": {"Ligar para cliente (retorno)"}, "area": {"crm"}, "priority": {"low"},
		"assignee_id": {agendaID(staff.User.ID)}, "due_on": {"2026-12-20"},
	}))

	agendaWantEditedTask(t, firm, task.ID, staff.User.ID)
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "task.updated", "subject_id": task.ID, "user_id": admin.User.ID})

	agendaRedirected(t, client.Delete("/erp/agenda/tasks/"+agendaID(task.ID)))
	agendaWantDeletedTask(firm, task.ID)
}

func agendaWantDeletedTask(firm *tests.Firm, taskID int64) {
	firm.Client.AssertDatabaseMissing("tasks", db.Values{"id": taskID})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "task.deleted", "subject_id": taskID, "firm_id": firm.Model.ID})
}

func agendaWantEditedTask(t testing.TB, firm *tests.Firm, taskID, assignee int64) {
	t.Helper()

	updated, err := model.Find[models.Task](firm.Client.Context(), taskID)
	if err != nil {
		t.Fatal(err)
	}
	if updated.Title != "Ligar para cliente (retorno)" || updated.Area != "crm" || updated.Priority != "low" ||
		*updated.AssigneeID != assignee || updated.Status != "todo" {
		t.Fatalf("editing must change the fields and never move the card: %+v", updated)
	}
}

// agendaMover moves a task and returns the stored row.
func agendaMover(t testing.TB, firm *tests.Firm, client *laraveltest.Client, taskID int64) func(string) models.Task {
	return func(status string) models.Task {
		t.Helper()

		agendaRedirected(t, client.Patch("/erp/agenda/tasks/"+agendaID(taskID)+"/status", url.Values{"status": {status}}))
		row, err := model.Find[models.Task](firm.Client.Context(), taskID)
		if err != nil {
			t.Fatal(err)
		}

		return row
	}
}

func agendaWalkColumns(t testing.TB, move func(string) models.Task) {
	t.Helper()

	if moved := move("in_progress"); moved.Status != "in_progress" || moved.CompletedAt != nil {
		t.Fatalf("in progress must not complete: %+v", moved)
	}
	if done := move("done"); done.Status != "done" || done.CompletedAt == nil {
		t.Fatalf("done must stamp completed_at: %+v", done)
	}
	if reopened := move("todo"); reopened.Status != "todo" || reopened.CompletedAt != nil {
		t.Fatalf("reopening clears completed_at: %+v", reopened)
	}
}

func TestMovingACardTracksCompletionAndLogsTheMove(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	staff := firm.Staff()
	task := firm.Task()
	move := agendaMover(t, firm, agendaWriter(staff), task.ID)

	agendaWalkColumns(t, move)
	entries, err := models.ActivityForFirm(firm.Client.Context(), firm.Model.ID, 10)
	if err != nil || !agendaLoggedMove(entries, "in_progress", "done") {
		t.Fatalf("the move from in_progress to done is not in the activity log (%v)", err)
	}
	invalid := tests.JSON(firm.ActingAs(staff)).PatchJSON("/erp/agenda/tasks/"+agendaID(task.ID)+"/status", map[string]any{"status": "archived"})
	tests.AssertValidation422(t, invalid, "status")
}

func agendaLoggedMove(entries []models.ActivityLog, from, to string) bool {
	for _, entry := range entries {
		meta := entry.Metadata.V
		if entry.Action == "task.status_changed" && meta["from"] == from && meta["to"] == to {
			return true
		}
	}

	return false
}
