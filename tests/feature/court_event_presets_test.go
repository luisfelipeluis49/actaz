package feature_test

import (
	"fmt"
	"strings"
	"testing"
	"time"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

func presetBody(rule, title string) map[string]any {
	return map[string]any{"rule": rule, "title": title, "soft_offset_days": 2}
}

func presetPath(h models.Hearing) string { return fmt.Sprintf("%s/%d/prazos", hearingsPath, h.ID) }

// hearingOn creates a hearing of the type at the UTC instant on the world's case.
func hearingOn(t testing.TB, w calendarWorld, hearingType, startsAt string) models.Hearing {
	t.Helper()

	return w.firm.Hearing(w.kase.ID, func(h *models.Hearing) { h.HearingType, h.StartsAt = hearingType, agendaUTC(t, startsAt) })
}

func deadlineCount(t testing.TB, w calendarWorld, caseID int64) int {
	t.Helper()

	n, err := model.Query[models.Deadline]().WhereEq("legal_case_id", caseID).Count(w.firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return int(n)
}

func TestAnInstructionHearingCreatesTheArt477ReportDeadline(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	// Thu 18/03/2027 at 14h in São Paulo.
	hearing := hearingOn(t, w, "instruction", "2027-03-18T17:00:00Z")
	res := w.admin.Client().WithoutRedirects().PostJSON(presetPath(hearing), presetBody("art_477_caput", "Perito: protocolo do laudo"))
	wantSaved(t, res)

	wantArt477Stored(t, w)
	meta := courtLogs(t, w.firm, "Hearing", hearing.ID)["hearing.deadline_created"]
	if meta["rule"] != "art_477_caput" || meta["legal_basis"] != "Art. 477, caput, CPC" || meta["deadline_id"] != float64(storedDeadlines(t, w)[0].ID) {
		t.Fatalf("audit metadata = %v", meta)
	}
}

// wantArt477Stored: 20 business days before Thu 18/03/2027 at the TJSP, hearing day excluded, is Thu 18/02/2027;
// the internal target 2 business days earlier is Tue 16/02/2027.
func wantArt477Stored(t testing.TB, w calendarWorld) {
	t.Helper()

	got := storedDeadlines(t, w)[0]
	wantDate(t, "trigger", *got.TriggerDate, "2027-03-18")
	wantDate(t, "fatal", got.FatalDeadline, "2027-02-18")
	wantDate(t, "soft", got.SoftDeadline, "2027-02-16")
	if got.Title != "Perito: protocolo do laudo (Art. 477, caput, CPC)" || *got.TriggerKind != deadlines.BackwardFromEvent || *got.Length != 20 {
		t.Fatalf("stored %+v", got)
	}
}

func TestTheArt334DeadlineSkipsTheRecessBackwards(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	// Thu 28/01/2027 at 10h in São Paulo.
	hearing := hearingOn(t, w, "conciliation", "2027-01-28T13:00:00Z")
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(presetPath(hearing), presetBody("art_334_5", "Réu: desinteresse na autocomposição")))

	// Art. 334 §5º: 10 business days back from Thu 28/01/2027; 20/12 to 20/01 is the Art. 220 CPC recess, so the
	// count resumes on Fri 18/12 and ends on Mon 14/12/2026.
	got := storedDeadlines(t, w)[0]
	wantDate(t, "fatal", got.FatalDeadline, "2026-12-14")
	if !got.Calculation.V.HasWarning("backward_deadline") {
		t.Fatalf("warnings = %+v", got.Calculation.V.Warnings)
	}
}

func TestAPresetMustMatchTheHearingTypeAndTheHearingMustStand(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	instruction := hearingOn(t, w, "instruction", "2027-03-18T17:00:00Z")
	client.PostJSON(presetPath(instruction), presetBody("art_334_5", "Réu")).AssertInvalidMessage("rule", "Este prazo não se aplica a este tipo de audiência.")
	client.PostJSON(presetPath(instruction), presetBody("art_999", "Qualquer")).AssertInvalidMessage("rule", "Selecione um prazo válido.")
	cancelled := w.firm.Hearing(w.kase.ID, func(h *models.Hearing) { h.HearingType, h.Status = "instruction", "cancelled" })
	client.PostJSON(presetPath(cancelled), presetBody("art_455_1", "Testemunha")).AssertInvalidMessage("rule", "A audiência foi cancelada: não há prazo a contar dela.")
	if n := deadlineCount(t, w, w.kase.ID); n != 0 {
		t.Fatalf("%d deadlines stored", n)
	}
}

func TestHearingPresetsNeedPermissionAndStayInTheFirm(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	w, foreign := calendarWorld{firm: home, admin: home.Admin(), kase: home.Case()}, newForeignWorld(t, other)
	own := home.Hearing(w.kase.ID)
	body := presetBody("art_455_1", "Testemunha")
	tests.AssertForbidden(t, tests.JSON(home.Staff().Client()).PostJSON(presetPath(own), body))
	tests.JSON(w.admin.Client()).PostJSON(presetPath(foreign.hearing), body).AssertNotFound()
	tests.JSON(other.Admin().Client()).PostJSON(presetPath(own), body).AssertNotFound()
	tests.AssertUnauthenticated(t, tests.JSON(home.Guest()).PostJSON(presetPath(own), body))
	if deadlineCount(t, w, w.kase.ID)+deadlineCount(t, w, foreign.kase.ID) != 0 {
		t.Fatal("a refused request stored a deadline")
	}
}

func TestASealedCasesHearingIsNotFoundForNonMembers(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	sealed := w.firm.SealedCase(w.admin, func(c *models.LegalCase) { c.Title = "Guarda do menor Joaquim" })
	hearing := w.firm.Hearing(sealed.ID, func(h *models.Hearing) {
		h.HearingType, h.StartsAt = "instruction", time.Date(2027, 3, 18, 17, 0, 0, 0, time.UTC)
	})

	// The autonomous lawyer may manage hearings but is not on the case's allow-list.
	tests.JSON(w.firm.Lawyer().Client()).PostJSON(presetPath(hearing), presetBody("art_455_1", "Testemunha")).AssertNotFound()
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(presetPath(hearing), presetBody("art_455_1", "Juntar AR da testemunha")))
	// Art. 455 §1º: 3 business days before Thu 18/03/2027 → Mon 15/03/2027.
	rows, err := model.Query[models.Deadline]().WhereEq("legal_case_id", sealed.ID).Get(w.firm.Client.Context())
	if err != nil || len(rows) != 1 {
		t.Fatalf("%d deadlines, err %v", len(rows), err)
	}
	wantDate(t, "fatal", rows[0].FatalDeadline, "2027-03-15")
	wantNoCaseText(t, w, hearing.ID)
}

// wantNoCaseText: the audit entry carries ids and the citation, never the case text.
func wantNoCaseText(t testing.TB, w calendarWorld, id int64) {
	t.Helper()

	meta := fmt.Sprint(courtLogs(t, w.firm, "Hearing", id)["hearing.deadline_created"])
	if !strings.Contains(meta, "Art. 455 §1º CPC") || strings.Contains(meta, "Joaquim") {
		t.Fatalf("audit metadata = %s", meta)
	}
}
