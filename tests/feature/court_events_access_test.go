package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestMembersWithoutCaseManagementCanReadButNotWrite(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	tests.AssertInertia(t, w.firm.Staff().Client().Get(courtEventsPage), "Erp/Law/Hearings/Index", map[string]any{"permissions.can_manage": false})
	wantWritesForbidden(t, w)
	tests.AssertForbidden(t, tests.JSON(w.firm.WithPermissions("agenda.view")).Get(courtEventsPage))
	tests.AssertUnauthenticated(t, tests.JSON(w.firm.Guest()).Get(courtEventsPage))
}

// wantWritesForbidden: a member who only views cases is refused every write.
func wantWritesForbidden(t testing.TB, w calendarWorld) {
	t.Helper()

	hearing, exam := w.firm.Hearing(w.kase.ID), w.firm.Examination(w.kase.ID)
	staff := tests.JSON(w.firm.Staff().Client())
	hearingPath, examPath := fmt.Sprintf("%s/%d", hearingsPath, hearing.ID), fmt.Sprintf("%s/%d", examinationsPath, exam.ID)
	tests.AssertForbidden(t, staff.PostJSON(hearingsPath, hearingBody(w.kase.ID)))
	tests.AssertForbidden(t, staff.PutJSON(hearingPath, hearingBody(w.kase.ID)))
	tests.AssertForbidden(t, staff.DeleteJSON(hearingPath))
	tests.AssertForbidden(t, staff.PostJSON(examinationsPath, examinationBody(w.kase.ID)))
	tests.AssertForbidden(t, staff.DeleteJSON(examPath))
	tests.AssertForbidden(t, staff.PostJSON(examPath+"/prazos", derivedBody("art_465_1", "2026-09-04")))
	tests.AssertForbidden(t, staff.PostJSON(hearingPath+"/prazos", map[string]any{"rule": "art_334_5"}))
}

// foreignWorld is a second firm with a hearing and an examination of its own.
type foreignWorld struct {
	firm    *tests.Firm
	kase    models.LegalCase
	hearing models.Hearing
	exam    models.ExpertExamination
}

func newForeignWorld(t testing.TB, other *tests.Firm) foreignWorld {
	t.Helper()

	kase := other.Case()
	at, due := agendaUTC(t, "2026-12-10T13:00:00Z"), agendaDayPtr(t, "2026-12-11")

	return foreignWorld{
		firm: other, kase: kase,
		hearing: other.Hearing(kase.ID, func(h *models.Hearing) { h.StartsAt = at }),
		exam:    other.Examination(kase.ID, func(e *models.ExpertExamination) { e.ReportDueOn = due }),
	}
}

func TestAnotherFirmsRecordsReturn404AndAreNeverListed(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	w, foreign := calendarWorld{firm: home, admin: home.Admin(), kase: home.Case()}, newForeignWorld(t, other)
	own := home.Hearing(w.kase.ID, func(h *models.Hearing) { h.StartsAt = agendaUTC(t, "2026-12-10T13:00:00Z") })

	wantForeignWritesNotFound(t, w, foreign)
	wantForeignLinksRefused(t, w, foreign)
	wantOwnListing(t, w, own.ID)
	tests.JSON(w.admin.Client()).Get(fmt.Sprintf("/erp/juridico/cases/%d", foreign.kase.ID)).AssertNotFound()
	theirs := foreign.firm.Admin().Client().Get(courtEventsPage + "?from=2026-12-01&to=2026-12-31")
	wantRowIDs(t, theirs.Prop[[]map[string]any]("hearings"), foreign.hearing.ID)
	wantRowIDs(t, theirs.Prop[[]map[string]any]("examinations"), foreign.exam.ID)
}

func wantForeignWritesNotFound(t testing.TB, w calendarWorld, f foreignWorld) {
	t.Helper()

	client := tests.JSON(w.admin.Client())
	hearing, exam := fmt.Sprintf("%s/%d", hearingsPath, f.hearing.ID), fmt.Sprintf("%s/%d", examinationsPath, f.exam.ID)
	client.PutJSON(hearing, hearingBody(w.kase.ID)).AssertNotFound()
	client.DeleteJSON(hearing).AssertNotFound()
	client.PutJSON(exam, examinationBody(w.kase.ID)).AssertNotFound()
	client.DeleteJSON(exam).AssertNotFound()
	client.PostJSON(exam+"/prazos", derivedBody("art_465_1", "2026-09-04")).AssertNotFound()
}

func wantForeignLinksRefused(t testing.TB, w calendarWorld, f foreignWorld) {
	t.Helper()

	client := tests.JSON(w.admin.Client())
	const refused = "Selecione um processo do escritório."
	client.PostJSON(hearingsPath, hearingBody(f.kase.ID)).AssertInvalidMessage("legal_case_id", refused)
	client.PostJSON(examinationsPath, examinationBody(f.kase.ID)).AssertInvalidMessage("legal_case_id", refused)
	foreignMember := override(hearingBody(w.kase.ID), map[string]any{"responsible_user_id": f.firm.Admin().User.ID})
	client.PostJSON(hearingsPath, foreignMember).AssertInvalidMessage("responsible_user_id", "Selecione um membro ativo do escritório.")
}

func wantRowIDs(t testing.TB, rows []map[string]any, want ...int64) {
	t.Helper()

	if len(rows) != len(want) {
		t.Fatalf("%d rows, want %d: %v", len(rows), len(want), rows)
	}
	for i, id := range want {
		if rows[i]["id"] != float64(id) {
			t.Fatalf("row %d is %v, want %d", i, rows[i]["id"], id)
		}
	}
}

func TestAFirmWithoutCasesGetsAnEmptyPage(t *testing.T) {
	t.Parallel()

	res := tests.NewFirm(t).Admin().Client().Get(courtEventsPage)
	for _, prop := range []string{"hearings", "examinations", "cases"} {
		if rows := res.Prop[[]any](prop); rows == nil || len(rows) != 0 {
			t.Fatalf("%s = %v, want an empty list", prop, rows)
		}
	}
}

func TestThePageListsUpcomingItemsAcrossCasesWithFilters(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	other := w.firm.Case()
	at := func(text string) func(*models.Hearing) {
		return func(h *models.Hearing) { h.StartsAt = agendaUTC(t, text) }
	}
	conciliation := w.firm.Hearing(w.kase.ID, at("2026-12-10T13:00:00Z"))
	instruction := w.firm.Hearing(other.ID, at("2026-12-20T13:00:00Z"), func(h *models.Hearing) { h.HearingType, h.Status = "instruction", "postponed" })
	w.firm.Hearing(w.kase.ID, at("2026-11-01T13:00:00Z"))
	dated := w.firm.Examination(other.ID, func(e *models.ExpertExamination) { e.ReportDueOn = agendaDayPtr(t, "2026-12-18") })
	undated := w.firm.Examination(w.kase.ID)

	res := w.firm.Staff().Client().Get(courtEventsPage + "?from=2026-12-01&to=2026-12-31")
	wantRowIDs(t, res.Prop[[]map[string]any]("hearings"), conciliation.ID, instruction.ID)
	wantRowIDs(t, res.Prop[[]map[string]any]("examinations"), dated.ID, undated.ID)
	wantLocalRow(t, res.Prop[[]map[string]any]("hearings")[0], w.kase.Title)
	wantFilteredPages(t, w.firm.Staff().Client(), other.ID, instruction.ID)
}

// wantLocalRow: the hearing shows its São Paulo day, time and case title.
func wantLocalRow(t testing.TB, row map[string]any, title string) {
	t.Helper()

	if row["date"] != "2026-12-10" || row["start_time"] != "10:00" || row["case_title"] != title {
		t.Fatalf("first hearing = %v", row)
	}
}

func wantFilteredPages(t testing.TB, staff *laraveltest.Client, caseID, instruction int64) {
	t.Helper()

	byCase := staff.Get(fmt.Sprintf("%s?from=2026-12-01&to=2026-12-31&kind=hearing&legal_case_id=%d", courtEventsPage, caseID))
	wantRowIDs(t, byCase.Prop[[]map[string]any]("hearings"), instruction)
	wantRowIDs(t, byCase.Prop[[]map[string]any]("examinations"))
	byStatus := staff.Get(courtEventsPage + "?from=2026-12-01&to=2026-12-31&status=postponed")
	wantRowIDs(t, byStatus.Prop[[]map[string]any]("hearings"), instruction)
}

func TestTheCaseDossierShowsItsHearingsAndExaminations(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	other := w.firm.Case()
	hearing := w.firm.Hearing(w.kase.ID)
	w.firm.Hearing(other.ID)
	fee := int64(250000)
	exam := w.firm.Examination(w.kase.ID, func(e *models.ExpertExamination) { e.FeeCents = &fee })

	path := fmt.Sprintf("/erp/juridico/cases/%d", w.kase.ID)
	res := tests.AssertInertia(t, w.admin.Client().Get(path), "Erp/Law/Cases/Show",
		map[string]any{"court_events.can_manage": true, "court_events.can_create_deadlines": true})
	wantRowIDs(t, res.Prop[[]map[string]any]("court_events.hearings"), hearing.ID)
	wantDossierExamination(t, res, exam.ID, fee)
	tests.AssertInertia(t, w.firm.Staff().Client().Get(path), "Erp/Law/Cases/Show", map[string]any{"court_events.can_manage": false})
}

func wantDossierExamination(t testing.TB, res *webtest.Response, id, fee int64) {
	t.Helper()

	rows := res.Prop[[]map[string]any]("court_events.examinations")
	wantRowIDs(t, rows, id)
	if rows[0]["fee_cents"] != float64(fee) {
		t.Fatalf("fee_cents = %v", rows[0]["fee_cents"])
	}
	codes := res.Prop[[]map[string]any]("court_events.derived_rules")
	if len(codes) != 2 || codes[0]["legal_basis"] != "Art. 465 §1º CPC" || codes[1]["legal_basis"] != "Art. 477 §1º CPC" {
		t.Fatalf("derived rules = %v", codes)
	}
}

// wantOwnListing: the page lists only the firm's hearing and offers only its case.
func wantOwnListing(t testing.TB, w calendarWorld, hearingID int64) {
	t.Helper()

	list := w.admin.Client().Get(courtEventsPage + "?from=2026-12-01&to=2026-12-31")
	wantRowIDs(t, list.Prop[[]map[string]any]("hearings"), hearingID)
	wantRowIDs(t, list.Prop[[]map[string]any]("examinations"))
	if got := len(list.Prop[[]map[string]any]("cases")); got != 1 {
		t.Fatalf("%d cases offered, want only the firm's", got)
	}
}
