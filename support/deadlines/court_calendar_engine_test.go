package deadlines_test

// Per-court calendar (#25) applied by the deadline engine (AGENTS.md rule 5). Every
// expected date was derived by hand from a printed 2026 calendar; the derivation is
// in each test's comment. Rules: docs/domain/court-calendar.md.

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

func tjspRequest(kind deadlines.TriggerKind, trigger string, length int) deadlines.Request {
	return proceduralAt(kind, trigger, length, "8.26")
}

func basisEntry(key string, kind deadlines.EntryType, from, to, title, basis string) deadlines.LocalEntry {
	e := entry(key, kind, from, to, title)
	e.LegalBasis = basis

	return e
}

// tjspJuly2026 is the TJSP statewide days in July 2026 (Provimento CSM nº
// 2.813/2025, as listed by TJSP's own feed; spike 0008 §8).
func tjspJuly2026() *deadlines.CourtCalendar {
	const basis = "Provimento CSM nº 2.813/2025"

	return calendarOf(
		basisEntry("data-magna", deadlines.EntryHoliday, "2026-07-09", "2026-07-09", "Data Magna do Estado de São Paulo", basis),
		basisEntry("ponte-10-07", deadlines.EntryNoCourtBusiness, "2026-07-10", "2026-07-10", "Suspensão do expediente", basis))
}

// Art. 216 and 219 CPC: court holidays and days without forensic business are not
// counted. Availability Mon 06/07/2026 → publication Tue 07/07 (Art. 224 §2º) →
// start day excluded. Count: Wed 08 (1), Thu 09 Data Magna skipped, Fri 10 no
// business skipped, Mon 13 (2), Tue 14 (3), Wed 15 (4), Thu 16/07 (5). National-only:
// 08, 09, 10, 13, 14 → Tue 14/07.
func TestDeadlineCrossingATJSPLocalHolidaySkipsIt(t *testing.T) {
	t.Parallel()
	req := tjspRequest(deadlines.Availability, "2026-07-06", 5)
	local := calcOn(t, tjspJuly2026(), req)

	assertDate(t, "publication", *local.PublicationDate, "2026-07-07")
	assertDate(t, "local fatal", local.FatalDate, "2026-07-16")
	assertDate(t, "national fatal", calc(t, req, deadlines.National{}).FatalDate, "2026-07-14")

	assertJulySkips(t, local)
}

func assertJulySkips(t *testing.T, local deadlines.Calculation) {
	t.Helper()
	magna, ponte := false, false
	for _, s := range stepsOf(local, deadlines.StepSkipped) {
		magna = magna || (s.Date == dt("2026-07-09") && strings.Contains(s.Description, "Data Magna") && *s.LegalBasis == "Provimento CSM nº 2.813/2025")
		ponte = ponte || s.Date == dt("2026-07-10")
	}
	assertTrue(t, "Data Magna and the bridge are skipped", magna && ponte)
	// A configured court year removes both "calendar not configured" warnings.
	for _, code := range []string{"court_calendar_missing", "movable_court_holidays_not_applied", "court_calendar_year_missing"} {
		assertTrue(t, "no "+code, !local.HasWarning(code))
	}
	// The trail records which entry revisions were in force (spike 0008 §7.6).
	want := []deadlines.EntryRef{{EntryKey: "data-magna", Revision: 1}, {EntryKey: "ponte-10-07", Revision: 1}}
	if len(local.CalendarEntries) != 2 || local.CalendarEntries[0] != want[0] || local.CalendarEntries[1] != want[1] {
		t.Errorf("entries = %+v", local.CalendarEntries)
	}
}

// TJSP Comunicado Conjunto 466/2026 suspended deadlines in some varas 22–26/06/2026
// (court open). Availability Fri 19/06 → Sat, Sun → publication Mon 22/06: a
// suspension day is still a business day for Art. 224 §2º (TODO(legal) L4).
// Counting: 23–26 suspended, Mon 29 (1), Tue 30 (2), Wed 01/07/2026 (3). National-only:
// 23, 24, 25 → Thu 25/06.
func TestASuspensionRangeStopsCountingButNotPublication(t *testing.T) {
	t.Parallel()
	cal := calendarOf(basisEntry("cc-466", deadlines.EntryDeadlineSuspension, "2026-06-22", "2026-06-26",
		"Migração SAJ → eproc", "Comunicado Conjunto nº 466/2026"))
	got := calcOn(t, cal, tjspRequest(deadlines.Availability, "2026-06-19", 3))

	assertDate(t, "publication", *got.PublicationDate, "2026-06-22")
	assertDate(t, "fatal", got.FatalDate, "2026-07-01")
	suspended := 0
	for _, s := range stepsOf(got, deadlines.StepSkipped) {
		if strings.Contains(s.Description, "suspensão de prazos") {
			suspended++
		}
	}
	if suspended != 4 {
		t.Errorf("suspended days = %d, want 4", suspended)
	}
}

// eprocOutage is TJSP Comunicado 84328: eproc unavailable for more than 60 minutes,
// 08h00–10h40 on Fri 27/11/2026.
func eprocOutage() *deadlines.CourtCalendar {
	return calendarOf(basisEntry("eproc-27-11", deadlines.EntrySystemUnavailability, "2026-11-27", "2026-11-27",
		"eproc indisponível das 08h00 às 10h40", "Comunicado TJSP 84328; CPC Art. 224 §1º; Lei 11.419/2006, Art. 10 §2º"))
}

// Art. 224 §1º CPC: "houver indisponibilidade da comunicação eletrônica" on the
// vencimento → next business day. Published Mon 23/11/2026, 4 days: Tue 24 (1), Wed
// 25 (2), Thu 26 (3), Fri 27 (4) = outage → Mon 30/11/2026.
func TestAnOutageOnTheEndDayPostponesOnlyTheEndDay(t *testing.T) {
	t.Parallel()
	got := calcOn(t, eprocOutage(), tjspRequest(deadlines.Publication, "2026-11-23", 4))

	assertDate(t, "fatal", got.FatalDate, "2026-11-30")
	found := false
	for _, s := range stepsOf(got, deadlines.StepPostponed) {
		found = found || (s.Date == dt("2026-11-30") && *s.LegalBasis == "Art. 224 §1º CPC")
	}
	assertTrue(t, "postponed step cites Art. 224 §1º", found)
}

// Art. 224 §1º CPC also protracts the dia do começo. Published Fri 27/11/2026
// (outage) → start Mon 30/11, excluded. Count: Tue 01/12 (1), Wed 02 (2), Thu 03 (3),
// Fri 04 (4), Mon 07/12/2026 (5). Without the outage: Mon 30/11 (1) … Fri 04/12 (5).
func TestAnOutageOnTheStartDayPostponesOnlyTheStartDay(t *testing.T) {
	t.Parallel()
	req := tjspRequest(deadlines.Publication, "2026-11-27", 5)
	got := calcOn(t, eprocOutage(), req)

	assertDate(t, "start", got.StartDate, "2026-11-30")
	assertDate(t, "fatal", got.FatalDate, "2026-12-07")
	assertDate(t, "national", calc(t, req, deadlines.National{}).FatalDate, "2026-12-04")
}

// Spike 0008 §7.4: an outage never skips a day mid-period (that would make the date
// later, the unsafe direction). Published Mon 23/11/2026, 5 days: 24, 25, 26, Fri 27
// outage counted (4), Mon 30/11/2026 (5).
func TestAnOutageInTheMiddleOfThePeriodIsStillCounted(t *testing.T) {
	t.Parallel()
	got := calcOn(t, eprocOutage(), tjspRequest(deadlines.Publication, "2026-11-23", 5))

	assertDate(t, "fatal", got.FatalDate, "2026-11-30")
	counted := false
	for _, s := range stepsOf(got, deadlines.StepCounted) {
		counted = counted || s.Date == dt("2026-11-27")
	}
	assertTrue(t, "27/11 counted", counted)
}

// Art. 216 CPC: a Saturday is already not a business day; a partial-hours entry on
// it changes nothing. Published Fri 13/11/2026, 1 day: Mon 16/11/2026.
func TestPartialHoursOnAWeekendHaveNoEffect(t *testing.T) {
	t.Parallel()
	cal := basisEntry("sabado", deadlines.EntryPartialHours, "2026-11-14", "2026-11-14", "Expediente reduzido", "teste")
	got := calcOn(t, calendarOf(cal), tjspRequest(deadlines.Publication, "2026-11-13", 1))

	assertDate(t, "fatal", got.FatalDate, "2026-11-16")
}

// TJSP recess 20–31/12/2026 (RITJSP Art. 116 §2º). Available Mon 14/12/2026, 15
// days, ends in 2027: the 2027 calendar is not marked complete here, so the result
// warns.
func TestAYearWithoutACompleteCalendarIsFlagged(t *testing.T) {
	t.Parallel()
	cal := calendarOf(basisEntry("recesso-2026", deadlines.EntryRecess, "2026-12-20", "2026-12-31",
		"Recesso forense", "RITJSP, Art. 116, §2º"))
	got := calcOn(t, cal, tjspRequest(deadlines.Availability, "2026-12-14", 15))

	assertDate(t, "fatal", got.FatalDate, "2027-02-05")
	assertTrue(t, "calendar is configured", !got.HasWarning("court_calendar_missing"))
	message := warningOf(t, got, "court_calendar_year_missing").Message
	assertTrue(t, "names 2027 only", strings.Contains(message, "2027") && !strings.Contains(message, "2026"))
}

func TestACourtWithoutACompleteYearKeepsTheMissingCalendarWarning(t *testing.T) {
	t.Parallel()
	got := calcOn(t, deadlines.NewCourtCalendar(nil, nil), tjspRequest(deadlines.Publication, "2026-03-02", 5))

	assertTrue(t, "calendar missing", got.HasWarning("court_calendar_missing"))
	assertTrue(t, "movable days missing", got.HasWarning("movable_court_holidays_not_applied"))
	assertTrue(t, "no entry revisions", len(got.CalendarEntries) == 0)
}

// Medium unknown: an electronic-only suspension is not applied (earlier date,
// conservative) and is reported. Published Mon 23/11/2026, 4 days → Fri 27/11/2026, as
// with no calendar at all.
func TestRecordsSpecificEntriesAreNotAppliedButReported(t *testing.T) {
	t.Parallel()
	restricted := basisEntry("eletronicos", deadlines.EntryDeadlineSuspension, "2026-11-24", "2026-11-25",
		"Suspensão só para autos eletrônicos", "teste")
	cal := deadlines.NewCourtCalendar(nil, []int{2026}).WithRecordsSpecific([]deadlines.LocalEntry{restricted})
	got := calcOn(t, cal, tjspRequest(deadlines.Publication, "2026-11-23", 4))

	assertDate(t, "fatal", got.FatalDate, "2026-11-27")
	assertTrue(t, "reported", got.HasWarning("court_calendar_records_specific"))
}
