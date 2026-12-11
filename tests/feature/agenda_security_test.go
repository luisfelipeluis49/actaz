package feature_test

import (
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/tests"
)

func agendaTaskTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	return tests.Target{ID: firm.Task().ID, Body: map[string]any{"title": "Revisada", "area": "law", "priority": "low"}}
}

func agendaMoveTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	return tests.Target{ID: firm.Task().ID, Body: map[string]any{"status": "done"}}
}

func agendaAppointmentTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	return tests.Target{ID: firm.Appointment().ID, Body: map[string]any{
		"title": "Remarcada", "area": "law", "starts_at": "2026-12-10T14:00", "ends_at": "2026-12-10T15:00"}}
}

func agendaTaskState(t testing.TB, firm *tests.Firm, id int64) any {
	row, err := model.Find[models.Task](firm.Client.Context(), id)
	if err != nil {
		return nil
	}

	return row
}

func agendaAppointmentState(t testing.TB, firm *tests.Firm, id int64) any {
	row, err := model.Find[models.Appointment](firm.Client.Context(), id)
	if err != nil {
		return nil
	}

	return row
}

func TestTheAgendaRoutesObeyTheSecurityMatrix(t *testing.T) {
	view, manage := policies.PermissionAgendaView, policies.PermissionAgendaManage
	rows := []tests.Endpoint{
		{Name: "crm board", Method: tests.MethodGet, Path: "/erp/crm/agenda", Permission: view},
		{Name: "law board", Method: tests.MethodGet, Path: "/erp/juridico/agenda", Permission: view},
		{Name: "adm board", Method: tests.MethodGet, Path: "/erp/adm/agenda", Permission: view},
		{Name: "create task", Method: tests.MethodPost, Path: "/erp/agenda/tasks", Permission: manage},
		{Name: "update task", Method: tests.MethodPut, Path: "/erp/agenda/tasks/{id}", Permission: manage, Create: agendaTaskTarget, State: agendaTaskState},
		{Name: "delete task", Method: tests.MethodDelete, Path: "/erp/agenda/tasks/{id}", Permission: manage, Create: agendaTaskTarget, State: agendaTaskState},
		{Name: "move task", Method: tests.MethodPatch, Path: "/erp/agenda/tasks/{id}/status", Permission: manage, Create: agendaMoveTarget, State: agendaTaskState},
		{Name: "create appointment", Method: tests.MethodPost, Path: "/erp/agenda/appointments", Permission: manage},
		{Name: "update appointment", Method: tests.MethodPut, Path: "/erp/agenda/appointments/{id}", Permission: manage, Create: agendaAppointmentTarget, State: agendaAppointmentState},
		{Name: "delete appointment", Method: tests.MethodDelete, Path: "/erp/agenda/appointments/{id}", Permission: manage, Create: agendaAppointmentTarget, State: agendaAppointmentState},
	}

	tests.RunSecurityMatrix(t, rows)
}

func TestTheBoardNeverSerializesNullLists(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	viewer := firm.UserWith(policies.PermissionAgendaView)
	res := tests.Visit(firm.ActingAs(viewer)).Get("/erp/crm/agenda")

	res.AssertOK()
	tests.AssertEmptyArrayNotNull(t, res, "tasks", "items", "cases", "members")
}

// A sealed case is invisible to the firm's members until they are on its
// allow-list; whoever sees it reads its decrypted title (Art. 189 CPC).
func TestASealedCaseReachesTheAgendaOnlyThroughItsAllowList(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	sealed := firm.AgendaCase(func(c *tests.AgendaCase) { c.Sealed, c.Title = true, "Segredo de família" })
	linked := firm.Task(func(r *models.Task) { r.LegalCaseID = &sealed.ID })
	outsider, insider := firm.Staff(), firm.Staff()
	firm.AllowOnCase(sealed.ID, insider)

	res := outsider.Client().Get("/erp/juridico/agenda?area=all")
	agendaNeither(t, agendaIDs(agendaProp(t, res, "cases"), ""), sealed.ID, "cases")
	agendaNeither(t, agendaIDs(agendaProp(t, res, "tasks"), ""), linked.ID, "tasks")
	tests.JSON(firm.ActingAs(outsider)).PatchJSON("/erp/agenda/tasks/"+agendaID(linked.ID)+"/status",
		map[string]any{"status": "done"}).AssertNotFound()

	seen := agendaProp(t, insider.Client().Get("/erp/juridico/agenda?area=all"), "cases")
	if len(seen) != 1 || seen[0]["title"] != "Segredo de família" {
		t.Fatalf("the allow-listed member reads the decrypted title, got %v", seen)
	}
}
