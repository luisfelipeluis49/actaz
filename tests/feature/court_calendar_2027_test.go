package feature_test

import (
	"context"
	"encoding/json"
	"fmt"
	"slices"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/zone"
	"github.com/luisfelipeluis49/actaz/tests"
)

type previewPayload struct {
	Calculation struct {
		FatalDate string `json:"fatal_date"`
		Warnings  []struct {
			Code string `json:"code"`
		} `json:"warnings"`
	} `json:"calculation"`
}

func seededUnitByCode(t *testing.T, w calendarWorld, code string) models.CourtUnit {
	t.Helper()
	unit, err := model.Query[models.CourtUnit]().WhereEq("external_code", code).First(w.firm.Client.Context())
	if err != nil {
		t.Fatalf("seeded unit %s: %v", code, err)
	}

	return unit
}

func preview2027(t *testing.T, w calendarWorld, courtRef, availability string, length int) previewPayload {
	t.Helper()
	url := fmt.Sprintf(
		"/erp/juridico/prazos/calculo?legal_case_id=%d&kind=procedural&trigger_kind=availability&trigger_date=%s&length=%d&unit=business_days&soft_offset_days=0&court_ref=%s",
		w.kase.ID, availability, length, courtRef,
	)
	res := tests.JSON(w.admin.Client()).Get(url).AssertOK()
	var out previewPayload
	if err := json.Unmarshal([]byte(res.Body), &out); err != nil {
		t.Fatal(err)
	}

	return out
}

func warningCodes2027(p previewPayload) []string {
	codes := make([]string, 0, len(p.Calculation.Warnings))
	for _, w := range p.Calculation.Warnings {
		codes = append(codes, w.Code)
	}

	return codes
}

func assertFatal2027(t *testing.T, w calendarWorld, ref, avail string, length int, want string) {
	t.Helper()
	if got := preview2027(t, w, ref, avail, length).Calculation.FatalDate; got != want {
		t.Fatalf("preview(%s, %s, %d) = %s, want %s", ref, avail, length, got, want)
	}
}

func TestA2027TRF3DeadlineSkipsHolyWeekAndTheCorpusChristiBridge(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)

	assertFatal2027(t, w, "4.03", "2027-03-22", 5, "2027-04-02")
	assertFatal2027(t, w, "4.03", "2027-05-24", 5, "2027-06-03")
}

func TestTRF3UnitDaysStayOnTheirUnit(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	sede, ms := seededUnitByCode(t, w, "trf3-sede-sp"), seededUnitByCode(t, w, "trf3-turma-ms")

	assertFatal2027(t, w, "4.03", "2027-08-23", 3, "2027-08-27")
	assertFatal2027(t, w, fmt.Sprintf("4.03/%d", sede.ID), "2027-08-23", 3, "2027-08-27")
	assertFatal2027(t, w, fmt.Sprintf("4.03/%d", ms.ID), "2027-08-23", 3, "2027-08-30")
	assertFatal2027(t, w, "4.03", "2027-01-21", 2, "2027-01-26")
	assertFatal2027(t, w, fmt.Sprintf("4.03/%d", sede.ID), "2027-01-21", 2, "2027-01-27")
}

func TestA2027TRT2DeadlineFollowsItsPortaria(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	sp := seededUnitByCode(t, w, "trt2-sao-paulo")

	assertFatal2027(t, w, "5.02", "2027-03-22", 5, "2027-04-02")
	assertFatal2027(t, w, "5.02", "2027-01-18", 5, "2027-01-29")
	assertFatal2027(t, w, fmt.Sprintf("5.02/%d", sp.ID), "2027-01-18", 5, "2027-02-01")
}

func TestTheNotConfiguredWarningIsGoneFor2027AtTheThreeCourts(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)

	for _, court := range []string{"8.26", "4.03", "5.02"} {
		codes := warningCodes2027(preview2027(t, w, court, "2027-05-24", 5))
		if slices.Contains(codes, "court_calendar_missing") || slices.Contains(codes, "court_calendar_year_missing") {
			t.Fatalf("%s 2027 unexpected missing warning: %v", court, codes)
		}
		if codes2028 := warningCodes2027(preview2027(t, w, court, "2027-12-10", 30)); !slices.Contains(codes2028, "court_calendar_year_missing") {
			t.Fatalf("%s 2028 expected court_calendar_year_missing: %v", court, codes2028)
		}
	}
}

func TestSaoPauloCityHolidaysAreCoveredAtTheThreeCourts(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	comarca, trt2SP, sede := seededUnitByCode(t, w, "7066"), seededUnitByCode(t, w, "trt2-sao-paulo"), seededUnitByCode(t, w, "trf3-sede-sp")

	for _, ref := range []string{fmt.Sprintf("8.26/%d", comarca.ID), fmt.Sprintf("4.03/%d", sede.ID), fmt.Sprintf("5.02/%d", trt2SP.ID)} {
		assertFatal2027(t, w, ref, "2027-05-24", 2, "2027-05-31")
		if got := preview2027(t, w, ref, "2027-01-21", 1).Calculation.FatalDate; got == "2027-01-25" {
			t.Fatalf("%s Jan 25 should be skipped", ref)
		}
	}
	assertFatal2027(t, w, fmt.Sprintf("8.26/%d", comarca.ID), "2027-03-24", 1, "2027-03-30")
}

func TestSeededStateAndCityHolidaysAreCivil(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	ctx := w.firm.Client.Context()

	for _, key := range []string{"tjsp-2026-data-magna", "trt2-2027-data-magna", "tjsp-2027-sp-aniversario", "tjsp-2026-sp-corpus-christi", "tjsp-2027-sp-sexta-paixao", "trf3-2027-sede-09-07"} {
		row, err := model.Query[models.CalendarEntry]().WhereEq("import_external_id", key).WhereEq("is_current", true).First(ctx)
		if err != nil || !row.IsCivilHoliday() {
			t.Fatalf("%s IsCivilHoliday = %v (err=%v), want true", key, row.IsCivilHoliday(), err)
		}
	}
	cc, err := model.Query[models.CalendarEntry]().WhereEq("import_external_id", "tjsp-2026-corpus-christi").WhereEq("is_current", true).First(ctx)
	if err != nil || cc.IsCivilHoliday() {
		t.Fatalf("tjsp-2026-corpus-christi IsCivilHoliday = %v (err=%v), want false", cc.IsCivilHoliday(), err)
	}
}

func TestReseedingKeepsZonesAndEntriesWithoutDuplicates(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	ctx := w.firm.Client.Context()
	e0, _ := model.Query[models.CalendarEntry]().Count(ctx)
	y0, _ := model.Query[models.CourtCalendarYear]().Count(ctx)
	c0, _ := model.Query[models.Court]().Count(ctx)
	w.firm.Client.Seed()
	e1, _ := model.Query[models.CalendarEntry]().Count(ctx)
	y1, _ := model.Query[models.CourtCalendarYear]().Count(ctx)
	c1, _ := model.Query[models.Court]().Count(ctx)
	if e1 != e0 || y1 != y0 || c1 != c0 {
		t.Fatalf("reseed changed counts: (%d,%d,%d) -> (%d,%d,%d)", e0, y0, c0, e1, y1, c1)
	}
	assertHigherCourtZones(t, w)
}

func assertHigherCourtZones(t *testing.T, w calendarWorld) {
	t.Helper()
	for _, spec := range []struct {
		seg int
		acr string
	}{{1, "STF"}, {3, "STJ"}} {
		c := seededCourt(t, w.firm, spec.seg, 0)
		if c.Acronym != spec.acr || c.TimeZone == nil || *c.TimeZone != zone.Name {
			t.Fatalf("court %s = %+v", spec.acr, c)
		}
	}
}

func TestTimeZonesComeFromTheUnitThenTheCourtThenSaoPaulo(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	ms := seededUnitByCode(t, w, "trf3-turma-ms")
	if ms.TimeZone == nil || *ms.TimeZone != "America/Campo_Grande" {
		t.Fatalf("ms.TimeZone = %v", ms.TimeZone)
	}
	assertResolvedZones(t, w, ms.ID)
	assertFiledAfterZones(t)
}

func assertResolvedZones(t *testing.T, w calendarWorld, msID int64) {
	t.Helper()
	msRef, _ := courtref.Parse(fmt.Sprintf("4.03/%d", msID))
	trf3Ref, _ := courtref.Parse("4.03")
	tjacRef, _ := courtref.Parse("8.01")
	tjspRef, _ := courtref.Parse("8.26")
	assertTimeZone(t, w, msRef, "America/Campo_Grande")
	assertTimeZone(t, w, trf3Ref, "America/Sao_Paulo")
	assertTimeZone(t, w, tjacRef, zone.Name)
	tjsp := w.court
	if err := model.Update(w.firm.Client.Context(), &tjsp, db.Values{"time_zone": "Mars/Olympus_Mons"}); err != nil {
		t.Fatal(err)
	}
	assertTimeZone(t, w, tjspRef, zone.Name)
}

func assertFiledAfterZones(t *testing.T) {
	t.Helper()
	filed, _ := time.Parse(time.RFC3339, "2027-03-16T03:30:00Z")
	if afterCG, err := models.FiledAfter(filed, ymd(2027, 3, 15), "America/Campo_Grande"); err != nil || afterCG {
		t.Fatalf("Campo Grande FiledAfter = %v, %v", afterCG, err)
	}
	if afterSP, err := models.FiledAfter(filed, ymd(2027, 3, 15), "America/Sao_Paulo"); err != nil || !afterSP {
		t.Fatalf("Sao Paulo FiledAfter = %v, %v", afterSP, err)
	}
}

func assertTimeZone(t *testing.T, w calendarWorld, ref courtref.Ref, want string) {
	t.Helper()
	got, err := models.TimeZoneFor(w.firm.Client.Context(), ref)
	if err != nil || got != want {
		t.Fatalf("TimeZoneFor(%v) = %q (%v), want %q", ref, got, err, want)
	}
}

func TestANewClosureBeforeAHearingProposesAnEarlierBackwardDate(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	ctx := w.firm.Client.Context()

	h := hearingOn(t, w, "instruction", "2027-03-18T17:00:00Z")
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(presetPath(h), presetBody("art_477_caput", "Perito: protocolo do laudo")))
	dl, err := model.Query[models.Deadline]().WhereEq("legal_case_id", w.kase.ID).First(ctx)
	if err != nil || dl.FatalDeadline != ymd(2027, 2, 18) {
		t.Fatalf("initial backward fatal = %v (%v), want 2027-02-18", dl.FatalDeadline, err)
	}
	body := override(holidayBody(w.court.ID), map[string]any{"starts_on": "2027-03-01", "ends_on": "2027-03-01", "legal_basis": "Comunicado de teste nº 1/2027"})
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(calendarPath, body))
	assertBackwardReviewProposed(t, ctx, dl.ID)
}

func assertBackwardReviewProposed(t *testing.T, ctx context.Context, deadlineID int64) {
	t.Helper()
	reloaded, _ := model.Query[models.Deadline]().WhereEq("id", deadlineID).First(ctx)
	if reloaded.FatalDeadline != ymd(2027, 2, 18) {
		t.Fatalf("fatal changed silently to %v", reloaded.FatalDeadline)
	}
	rev, err := model.Query[models.DeadlineReview]().WhereEq("deadline_id", deadlineID).First(ctx)
	if err != nil || rev.Status != "pending" || rev.ProposedFatalDeadline != ymd(2027, 2, 17) {
		t.Fatalf("review = %+v (err=%v), want pending proposing 2027-02-17", rev, err)
	}
}
