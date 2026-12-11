package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestEachAreaRouteOpensTheSharedBoardWithItsAreaPreselected(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	client := firm.Staff().Client()

	for path, area := range map[string]string{"/erp/crm/agenda": "crm", "/erp/juridico/agenda": "law", "/erp/adm/agenda": "adm"} {
		client.Get(path).AssertOK().AssertInertia("Erp/Agenda/Index").
			AssertProp("route_area", area).AssertProp("filters.area", area).
			AssertInertiaMatches(func(props *webtest.JSON) { props.Has("tasks").Has("items").Has("members") })
	}

	client.Get("/erp/crm/agenda?area=all").AssertInertia("Erp/Agenda/Index").
		AssertProp("route_area", "crm").AssertProp("filters.area", "all")
}

func TestTheBoardRequiresAgendaView(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	outsider := firm.UserWith("crm.contacts.view")

	tests.AssertForbidden(t, outsider.Client().Get("/erp/juridico/agenda"))
	tests.AssertUnauthenticated(t, firm.Guest().Get("/erp/juridico/agenda"))
}

type agendaBoardFixture struct {
	client                        *laraveltest.Client
	caseID                        int64
	lawMine, lawAdmin, crm, other int64
}

func newAgendaBoardFixture(t *testing.T) agendaBoardFixture {
	firm := tests.NewFirm(t)
	staff, admin := firm.Staff(), firm.Admin()
	caseA := firm.AgendaCase()
	mine := firm.Task(func(r *models.Task) {
		r.AssigneeID, r.DueOn, r.LegalCaseID = &staff.User.ID, agendaDayPtr(t, "2026-12-10"), &caseA.ID
	})
	theirs := firm.Task(func(r *models.Task) { r.AssigneeID, r.DueOn = &admin.User.ID, agendaDayPtr(t, "2027-02-01") })
	crm := firm.Task(func(r *models.Task) { r.Area = "crm" })

	return agendaBoardFixture{
		client: staff.Client(), caseID: caseA.ID, lawMine: mine.ID, lawAdmin: theirs.ID, crm: crm.ID, other: firm.Another().Task().ID,
	}
}

func TestTheBoardFiltersTasksByAreaAssigneeDueRangeAndCase(t *testing.T) {
	t.Parallel()

	fx := newAgendaBoardFixture(t)
	byArea := agendaTaskIDs(t, fx.client, "/erp/juridico/agenda")
	if !agendaHasID(byArea, fx.lawMine) || !agendaHasID(byArea, fx.lawAdmin) || agendaHasID(byArea, fx.crm) || agendaHasID(byArea, fx.other) {
		t.Fatalf("the law board lists the law tasks of the firm only, got %v", byArea)
	}
	all := agendaTaskIDs(t, fx.client, "/erp/juridico/agenda?area=all")
	if !agendaHasID(all, fx.crm) || agendaHasID(all, fx.other) {
		t.Fatalf("area=all lists CRM tasks and never another firm's, got %v", all)
	}
	agendaWantOnly(t, agendaTaskIDs(t, fx.client, "/erp/juridico/agenda?assignee=me"), fx.lawMine)
	agendaWantOnly(t, agendaTaskIDs(t, fx.client, "/erp/juridico/agenda?from=2026-12-01&to=2026-12-31"), fx.lawMine)
	agendaWantOnly(t, agendaTaskIDs(t, fx.client, fmt.Sprintf("/erp/juridico/agenda?legal_case_id=%d", fx.caseID)), fx.lawMine)
}

func agendaWantOnly(t testing.TB, got []int64, want int64) {
	t.Helper()

	if len(got) != 1 || got[0] != want {
		t.Fatalf("got task IDs %v, want only %d", got, want)
	}
}
