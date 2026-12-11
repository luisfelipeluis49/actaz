package feature_test

import (
	"encoding/json"
	"net/url"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func agendaAppointmentByTitle(t testing.TB, firm *tests.Firm, title string) models.Appointment {
	t.Helper()

	row, err := model.Query[models.Appointment]().WhereEq("title", title).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("appointment %q not created: %v", title, err)
	}

	return row
}

func agendaUTC(t testing.TB, text string) time.Time {
	t.Helper()

	at, err := time.Parse(time.RFC3339, text)
	if err != nil {
		t.Fatal(err)
	}

	return at
}

func TestAppointmentsAreStoredInUTCAndShownOnTheSaoPauloDay(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, staff := firm.Admin(), firm.Staff()

	agendaRedirected(t, agendaWriter(admin).Post("/erp/agenda/appointments", url.Values{
		"title": {"Reunião com cliente"}, "area": {"crm"}, "starts_at": {"2026-12-03T23:30"}, "ends_at": {"2026-12-04T00:15"},
		"location": {"https://meet.example.com/abc"}, "responsible_user_id": {agendaID(staff.User.ID)}, "notes": {"Levar contrato"},
	}))

	row := agendaAppointmentByTitle(t, firm, "Reunião com cliente")
	agendaWantStoredInUTC(t, row, firm.Model.ID, admin.User.ID)
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "appointment.created", "subject_id": row.ID})
	agendaWantOnLocalDay(t, admin.Client().Get("/erp/crm/agenda?view=week&week=2026-12-03"), row.ID)
}

func agendaWantStoredInUTC(t testing.TB, row models.Appointment, firmID, creator int64) {
	t.Helper()

	if !row.StartsAt.Equal(agendaUTC(t, "2026-12-04T02:30:00Z")) {
		t.Fatalf("23:30 in São Paulo (UTC-3) is 02:30 UTC, got %v", row.StartsAt)
	}
	if row.FirmID != firmID || *row.CreatedByID != creator || row.AllDay {
		t.Fatalf("unexpected appointment %+v", row)
	}
}

func agendaWantOnLocalDay(t testing.TB, res *webtest.Response, appointmentID int64) {
	t.Helper()

	res.AssertInertia("Erp/Agenda/Index").AssertProp("range.start", "2026-11-30").AssertProp("range.end", "2026-12-06")
	for _, item := range agendaProp(t, res, "items") {
		if item["kind"] == "appointment" && item["id"] == float64(appointmentID) && item["date"] == "2026-12-03" &&
			item["start_time"] == "23:30" && item["starts_local"] == "2026-12-03T23:30" {
			return
		}
	}
	t.Fatal("the appointment is not on its São Paulo day in the week view")
}

func TestAppointmentsMustEndAfterTheyStart(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	client := tests.JSON(firm.ActingAs(firm.Admin()))

	res := client.PostJSON("/erp/agenda/appointments", map[string]any{
		"title": "Audiência interna", "area": "law", "starts_at": "2026-12-03T10:00", "ends_at": "2026-12-03T09:00"})
	tests.AssertValidation422(t, res, "ends_at")
	res.AssertInvalidMessage("ends_at", "O término deve ser depois do início.")

	bad := client.PostJSON("/erp/agenda/appointments", map[string]any{
		"title": "Audiência interna", "area": "law", "starts_at": "03/12/2026", "ends_at": "2026-12-03T09:00"})
	tests.AssertValidation422(t, bad, "starts_at")
}

func TestAllDayAppointmentsCoverTheWholeSaoPauloDay(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)

	agendaRedirected(t, agendaWriter(firm.Admin()).Post("/erp/agenda/appointments", url.Values{
		"title": {"Mutirão de conciliação"}, "area": {"law"}, "starts_at": {"2026-12-07T15:00"},
		"ends_at": {"2026-12-08T09:00"}, "all_day": {"1"},
	}))

	row := agendaAppointmentByTitle(t, firm, "Mutirão de conciliação")
	if !row.AllDay || !row.StartsAt.Equal(agendaUTC(t, "2026-12-07T03:00:00Z")) || !row.EndsAt.Equal(agendaUTC(t, "2026-12-09T02:59:00Z")) {
		t.Fatalf("an all-day appointment covers 00:00 to 23:59 local, got %+v", row)
	}
}

func TestUpdatingAndDeletingAppointmentsAreLogged(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	client := agendaWriter(firm.Admin())
	row := firm.Appointment()

	agendaRedirected(t, client.Put("/erp/agenda/appointments/"+agendaID(row.ID), url.Values{
		"title": {"Reunião remarcada"}, "area": {"adm"}, "starts_at": {"2026-12-10T14:00"},
		"ends_at": {"2026-12-10T15:00"}, "location": {"Sala 2"},
	}))

	agendaWantMovedAppointment(t, firm, row.ID)
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "appointment.updated", "subject_id": row.ID})

	agendaRedirected(t, client.Delete("/erp/agenda/appointments/"+agendaID(row.ID)))

	firm.Client.AssertDatabaseMissing("appointments", db.Values{"id": row.ID})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "appointment.deleted", "subject_id": row.ID})
}

func agendaWantMovedAppointment(t testing.TB, firm *tests.Firm, appointmentID int64) {
	t.Helper()

	updated, err := model.Find[models.Appointment](firm.Client.Context(), appointmentID)
	if err != nil {
		t.Fatal(err)
	}
	if updated.Title != "Reunião remarcada" || updated.Area != "adm" || *updated.Location != "Sala 2" ||
		!updated.StartsAt.Equal(agendaUTC(t, "2026-12-10T17:00:00Z")) {
		t.Fatalf("unexpected update %+v", updated)
	}
}

func TestAppointmentsRejectACaseFromAnotherFirm(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	client := tests.JSON(mine.ActingAs(mine.Admin()))
	caseB, adminB := theirs.AgendaCase(), theirs.Admin()
	base := func() map[string]any {
		return map[string]any{"title": "Compromisso invasor", "area": "law", "starts_at": "2026-12-03T10:00", "ends_at": "2026-12-03T11:00"}
	}

	foreignCase := base()
	foreignCase["legal_case_id"] = caseB.ID
	tests.AssertValidation422(t, client.PostJSON("/erp/agenda/appointments", foreignCase), "legal_case_id")

	foreignMember := base()
	foreignMember["responsible_user_id"] = adminB.User.ID
	tests.AssertValidation422(t, client.PostJSON("/erp/agenda/appointments", foreignMember), "responsible_user_id")

	mine.Client.AssertDatabaseMissing("appointments", db.Values{"title": "Compromisso invasor"})
}

// The audit entry of an update is written from the row model.Update reloaded,
// so it carries the new period and area, not the values before the edit.
func TestUpdatingAnAppointmentLogsTheNewPeriodAndArea(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Appointment(func(a *models.Appointment) { a.Area = models.AreaLaw })

	agendaRedirected(t, agendaWriter(firm.Admin()).Put("/erp/agenda/appointments/"+agendaID(row.ID), url.Values{
		"title": {"Reunião"}, "area": {"adm"}, "starts_at": {"2026-12-10T14:00"}, "ends_at": {"2026-12-10T15:30"},
	}))

	entry := agendaEntry(t, firm, "appointment.updated", row.ID)
	want := `{"area":"adm","ends_at":"2026-12-10T18:30:00Z","legal_case_id":null,"responsible_user_id":null,"starts_at":"2026-12-10T17:00:00Z"}`
	if got, _ := json.Marshal(entry.Metadata.V); string(got) != want {
		t.Fatalf("audit metadata = %s, want %s", got, want)
	}
}

func agendaEntry(t testing.TB, firm *tests.Firm, action string, subjectID int64) models.ActivityLog {
	t.Helper()

	entry, err := model.Query[models.ActivityLog]().WhereEq("action", action).WhereEq("subject_id", subjectID).
		First(firm.Client.Context())
	if err != nil {
		t.Fatalf("no %s entry: %v", action, err)
	}

	return entry
}
