package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

// tjspClosure is a firm closure on 15/09/2026 at the TJSP, built for the service.
func tjspClosure(courtID int64, title string) models.EntryFields {
	return models.EntryFields{
		Scope: models.ScopeTribunal, CourtID: &courtID, AppliesTo: models.AppliesAll, EntryType: deadlines.EntryNoCourtBusiness,
		StartsOn: ymd(2026, 9, 15), EndsOn: ymd(2026, 9, 15), Title: title, LegalBasis: "Comunicado de teste nº 2/2026",
		SourceURL: ptr("https://www.tjsp.jus.br/Comunicado/2"),
	}
}

func TestFirmEntriesAreIsolatedAcrossTenants(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	other := tests.NewFirm(t)
	closure := tjspClosure(w.court.ID, "Fechamento exclusivo do escritório B")
	entryB, err := courtcalendar.CreateForFirm(other.Client.Context(), other.Model.ID, other.Admin().User.ID, closure, models.OutageFields{})
	if err != nil {
		t.Fatal(err)
	}
	client := w.admin.Client()
	index := fmt.Sprintf("%s?court_id=%d&year=2026", calendarPath, w.court.ID)
	tests.AssertNoLeak(t, client.Get(index), "Fechamento exclusivo do escritório B")
	client.Get(fmt.Sprintf("%s/%d/editar", calendarPath, entryB.ID)).AssertNotFound()
	tests.JSON(client).PostJSON(fmt.Sprintf("%s/%d/revogacao", calendarPath, entryB.ID), map[string]any{"reason": "x"}).AssertNotFound()
	// Firm B's closure on 15/09 is never applied to firm A's deadline: still Tue 29/09/2026.
	wantDate(t, "fatal date", w.proceduralDeadline(t).FatalDeadline, "2026-09-29")
	tests.Visit(other.Admin().Client()).Get(index).AssertSee("Fechamento exclusivo do escritório B")
}

func TestGlobalEntriesAreReadOnlyForFirms(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	magna := seededEntry(t, w.firm, "tjsp-2026-data-magna")
	client := w.admin.Client()
	tests.AssertForbidden(t, client.Get(fmt.Sprintf("%s/%d/editar", calendarPath, magna.ID)))
	body := holidayBody(w.court.ID)
	body["change_reason"] = "tentativa"
	tests.AssertForbidden(t, tests.JSON(client).PutJSON(fmt.Sprintf("%s/%d", calendarPath, magna.ID), body))
	tests.AssertForbidden(t, tests.JSON(client).PostJSON(fmt.Sprintf("%s/%d/revogacao", calendarPath, magna.ID), map[string]any{"reason": "tentativa"}))

	unchanged, err := model.Query[models.CalendarEntry]().WhereEq("id", magna.ID).First(w.firm.Client.Context())
	if err != nil || !unchanged.IsCurrent || unchanged.Status != models.EntryActive {
		t.Fatalf("the global entry changed: %+v: %v", unchanged, err)
	}
}

func TestCalendarPermissionsFollowTheProfiles(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	tests.AssertUnauthenticated(t, w.firm.Guest().Get(calendarPath))
	tests.AssertForbidden(t, w.firm.Staff().Client().Get(calendarPath))
	tests.AssertInertia(t, w.firm.Supervised().Client().Get(calendarPath), "Erp/Law/Calendar/Index", map[string]any{"can_manage": false})
	tests.AssertForbidden(t, tests.JSON(w.firm.Supervised().Client()).PostJSON(calendarPath, holidayBody(w.court.ID)))
	tests.AssertInertia(t, w.admin.Client().Get(calendarPath), "Erp/Law/Calendar/Index", map[string]any{"can_manage": true})
}

func calendarBody(w calendarWorld, change func(map[string]any)) map[string]any {
	body := holidayBody(w.court.ID)
	change(body)

	return body
}

func TestEntriesRequireASourceAndValidRanges(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	noSource := calendarBody(w, func(b map[string]any) { b["source_url"] = "" })
	tests.AssertValidation422(t, client.PostJSON(calendarPath, noSource), "source_url")
	backwards := calendarBody(w, func(b map[string]any) { b["ends_on"] = "2026-09-14" })
	client.PostJSON(calendarPath, backwards).AssertInvalidMessage("ends_on", "A data final não pode ser anterior à inicial.")
	// Art. 224 §1º CPC: partial hours and outages are single days with a time.
	outage := calendarBody(w, func(b map[string]any) { b["entry_type"], b["ends_on"] = "system_unavailability", "2026-09-16" })
	res := client.PostJSON(calendarPath, outage)
	tests.AssertValidation422(t, res, "ends_on")
	tests.AssertValidation422(t, res, "starts_time")
	if n, _ := model.Query[models.CalendarEntry]().WhereEq("firm_id", w.firm.Model.ID).Count(w.firm.Client.Context()); n != 0 {
		t.Fatalf("%d entries stored from invalid forms", n)
	}
}

func TestSuggestionsAreApprovedOrRejectedPerFirm(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	other := tests.NewFirm(t)
	wantSuggestions(t, w.admin, 3)
	trf3 := seededEntry(t, w.firm, "trf3-2026-03-02")
	cnj := seededEntry(t, w.firm, "cnj-portaria-551-2026")
	approve := fmt.Sprintf("%s/sugestoes/%d/aprovacao", calendarPath, trf3.ID)
	body := holidayBody(*trf3.CourtID)
	body["starts_on"], body["ends_on"], body["title"] = "2026-03-02", "2026-03-02", "Suspensão na Torre Sul (conferido)"
	tests.AssertForbidden(t, tests.JSON(w.firm.Supervised().Client()).PostJSON(approve, body))
	w.admin.Client().WithoutRedirects().PostJSON(approve, body).AssertFound()
	reject := fmt.Sprintf("%s/sugestoes/%d/rejeicao", calendarPath, cnj.ID)
	w.admin.Client().WithoutRedirects().PostJSON(reject, map[string]any{"reason": "Aguardando confirmação do alcance"}).AssertFound()

	wantApproved(t, w, trf3)
	wantSuggestions(t, w.admin, 1)
	wantSuggestions(t, other.Admin(), 3)
}

func wantApproved(t *testing.T, w calendarWorld, trf3 models.CalendarEntry) {
	t.Helper()

	ctx := w.firm.Client.Context()
	approved, err := model.Query[models.CalendarEntry]().WhereEq("firm_id", w.firm.Model.ID).WhereEq("status", "active").First(ctx)
	if err != nil || *approved.ImportExternalID != "trf3-2026-03-02" || approved.Title != "Suspensão na Torre Sul (conferido)" {
		t.Fatalf("approved entry = %+v: %v", approved, err)
	}
	// The global suggestion is untouched for every other firm.
	global, err := model.Query[models.CalendarEntry]().WhereEq("id", trf3.ID).First(ctx)
	if err != nil || global.Status != models.EntrySuggested {
		t.Fatalf("the global suggestion = %+v: %v", global, err)
	}
	wantLog(t, w, "calendar_entry.suggestion_approved", approved.ID)
}

func wantSuggestions(t testing.TB, member *tests.Member, want int) {
	t.Helper()

	res := tests.AssertInertia(t, member.Client().Get(calendarPath+"/sugestoes"), "Erp/Law/Calendar/Suggestions", nil)
	if got := len(res.Prop[[]any]("suggestions")); got != want {
		t.Fatalf("suggestions = %d, want %d", got, want)
	}
}
