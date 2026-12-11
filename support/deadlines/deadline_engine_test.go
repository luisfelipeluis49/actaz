package deadlines_test

// Deadline engine tests (AGENTS.md rule 5). Every expected date was derived by
// hand from a printed calendar, never by running the engine; the derivation is in
// each row's comment. Statutory text: docs/domain/deadlines.md.

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

var nationalCases = []testCase{
	{
		// Avail. Mon 02/03/2026 → publication Tue 03/03 → day 1 Wed 04/03;
		// 4,5,6,9,10,11,12,13,16,17,18,19,20,23,24 → 15th = Tue 24/03.
		name: "simple 15 business days from availability", basis: "Art. 219; Art. 224 caput, §§2º-3º CPC",
		req: procedural(deadlines.Availability, "2026-03-02", 15), fatal: "2026-03-24",
	},
	{
		// Publication Fri 06/03/2026 (excluded) → Mon 9(1), 10, 11, 12, Fri 13(5).
		name: "deadline starting on a Friday", basis: "Art. 224 caput e §3º CPC",
		req: procedural(deadlines.Publication, "2026-03-06", 5), fatal: "2026-03-13",
	},
	{
		// Avail. Fri 04/09/2026; Mon 07/09 is a national holiday → publication Tue 08/09 →
		// day 1 Wed 09/09; 9,10,11,14,15,16,17,18,21,22,23,24,25,28,29 → 15th = Tue 29/09.
		name: "availability on a Friday before a Monday holiday", basis: "Art. 224 §2º CPC; Lei 11.419/2006 Art. 4º §3º; Lei 662/1949",
		req: procedural(deadlines.Availability, "2026-09-04", 15), fatal: "2026-09-29",
	},
	{
		// Avail. Mon 14/12/2026 → publ. Tue 15/12 → 16(1), 17(2), 18(3); 19/12 Sat; 20/12–20/01
		// suspended; Thu 21/01/2027(4), 22(5), 25(6), 26(7), 27(8), 28(9), 29(10), 01/02(11), 2(12),
		// 3(13), 4(14), Fri 05/02(15).
		name: "year boundary across the Art. 220 recess", basis: "Art. 220 CPC",
		req: procedural(deadlines.Availability, "2026-12-14", 15), fatal: "2027-02-05",
	},
	{
		// Avail. Thu 14/01/2027 → publ. Fri 15/01 (a business day inside the recess) → counting
		// resumes Thu 21/01; 21, 22, 25, 26, 27 → Wed 27/01.
		name: "publication inside the recess starts counting on 21/01", basis: "Art. 220 e Art. 224 §3º CPC",
		req: procedural(deadlines.Availability, "2027-01-14", 5), fatal: "2027-01-27",
	},
	{
		// Federal court: Carnaval Mon 16/02 and Tue 17/02/2026 (Easter 05/04/2026 − 48/47 days).
		// Publication Thu 12/02 → Fri 13(1), Wed 18(2), 19(3), 20(4), Mon 23(5).
		name: "Carnaval in the Justiça Federal", basis: "Lei 5.010/1966, Art. 62, III",
		req: onCourt(procedural(deadlines.Publication, "2026-02-12", 5), "4.03"), fatal: "2026-02-23",
	},
	{
		// State court: Carnaval is not a national holiday → Fri 13(1), Mon 16(2), 17(3), 18(4), Thu 19(5).
		name: "Carnaval not applied to a state court without a local calendar", basis: "Lei 662/1949 (Carnaval não é feriado nacional) — TODO(legal) #25",
		req: onCourt(procedural(deadlines.Publication, "2026-02-12", 5), "8.26"), fatal: "2026-02-19",
	},
	{
		// Federal court: Semana Santa Wed 01/04 – Sun 05/04/2026. Publication Mon 30/03 → Tue 31(1),
		// Wed 1–Sun 5 skipped, Mon 06/04(2), 7(3), 8(4), Thu 09/04(5).
		name: "Holy Week in the Justiça Federal", basis: "Lei 5.010/1966, Art. 62, II",
		req: onCourt(procedural(deadlines.Publication, "2026-03-30", 5), "4.03"), fatal: "2026-04-09",
	},
	{
		// Publication Thu 19/11/2026; Fri 20/11 is a national holiday since 2024 → Mon 23/11(1).
		name: "Consciência Negra (20/11)", basis: "Lei 14.759/2023",
		req: procedural(deadlines.Publication, "2026-11-19", 1), fatal: "2026-11-23",
	},
	{
		// Publication Fri 09/10/2026; Mon 12/10 is a national holiday → Tue 13/10(1).
		name: "Nossa Senhora Aparecida (12/10)", basis: "Lei 6.802/1980",
		req: procedural(deadlines.Publication, "2026-10-09", 1), fatal: "2026-10-13",
	},
	{
		// Publication Mon 02/03/2026, 15 days doubled = 30: March 3,4,5,6 (4); 9–13 (9); 16–20 (14);
		// 23–27 (19); 30,31 (21); April 1 (22), 2 (23), 3 (24, Good Friday is not national); 6–10 (29);
		// Mon 13/04 (30).
		name: "doubled deadline for the Fazenda Pública", basis: "Art. 183 CPC",
		req:   doubled(procedural(deadlines.Publication, "2026-03-02", 15), deadlines.PublicTreasury),
		fatal: "2026-04-13",
	},
	{
		// Sent Mon 02/03/2026 + 10 calendar days = Thu 12/03 (tacit intimation) → Fri 13(1), 16, 17, 18, Thu 19/03(5).
		name: "tacit electronic intimation", basis: "Lei 11.419/2006, Art. 5º §3º; Art. 231, V, CPC",
		req: procedural(deadlines.TacitElectronic, "2026-03-02", 5), fatal: "2026-03-19",
	},
	{
		// Sent Wed 04/03/2026 + 10 = Sat 14/03; no shift (TODO(legal)) → Mon 16(1), 17, 18, 19, Fri 20/03(5).
		name: "tacit intimation ending on a Saturday is not shifted", basis: "Lei 11.419/2006, Art. 5º §3º — TODO(legal)",
		req: procedural(deadlines.TacitElectronic, "2026-03-04", 5), fatal: "2026-03-20",
	},
	{
		// Consultation Sat 07/03/2026 → intimation Mon 09/03 → Tue 10(1), 11, 12, 13, Mon 16/03(5).
		name: "electronic consultation on a non-working day", basis: "Lei 11.419/2006, Art. 5º §2º",
		req: procedural(deadlines.Intimation, "2026-03-07", 5), fatal: "2026-03-16",
	},
}

func TestProceduralDeadlinesOnTheNationalCalendar(t *testing.T) {
	t.Parallel()
	assertCases(t, nationalCases, deadlines.National{})
}

const (
	closedEarly  = "expediente encerrado mais cedo"
	systemOutage = "indisponibilidade do sistema"
)

var art224Cases = []struct {
	cal  deadlines.Calendar
	want testCase
}{
	// Publication Fri 06/03 → 9, 10, 11, 12, Fri 13(5); 13 closed early → Mon 16/03.
	{
		deadlines.WeekendsOnly().With(dt("2026-03-13"), deadlines.PartialHours, closedEarly),
		testCase{"end day with partial hours", "Art. 224 §1º CPC", procedural(deadlines.Publication, "2026-03-06", 5), "2026-03-16"},
	},
	// Same, but the outage is the end day.
	{
		deadlines.WeekendsOnly().With(dt("2026-03-13"), deadlines.SystemUnavailable, systemOutage),
		testCase{"end day with electronic system unavailable", "Art. 224 §1º CPC", procedural(deadlines.Publication, "2026-03-06", 5), "2026-03-16"},
	},
	// Partial hours on Wed 11/03, mid-period, still counts → Fri 13/03. TODO(legal) confirm mid-period counting.
	{
		deadlines.WeekendsOnly().With(dt("2026-03-11"), deadlines.PartialHours, closedEarly),
		testCase{"partial hours mid-period still counts", "Art. 224 §1º CPC (só começo e vencimento)", procedural(deadlines.Publication, "2026-03-06", 5), "2026-03-13"},
	},
	// Start day Fri 06/03 partial → start Mon 09/03 → 10, 11, 12, 13, Mon 16/03(5).
	{
		deadlines.WeekendsOnly().With(dt("2026-03-06"), deadlines.PartialHours, "expediente iniciado depois da hora normal"),
		testCase{"start day with partial hours", "Art. 224 §1º CPC", procedural(deadlines.Publication, "2026-03-06", 5), "2026-03-16"},
	},
}

func TestArt224Paragraph1PostponesOnlyStartAndEndDays(t *testing.T) {
	t.Parallel()
	for _, c := range art224Cases {
		assertCases(t, []testCase{c.want}, c.cal)
	}
}

// Art. 224 §1º + Art. 220 CPC: publication Fri 18/12/2026 with partial hours →
// start day Mon 21/12 (a business day, though inside the recess) → counting
// resumes Thu 21/01/2027 → 1 business day = 21/01/2027.
func TestStartDayPostponedIntoTheRecessIsNotPushedPastIt(t *testing.T) {
	t.Parallel()
	cal := deadlines.WeekendsOnly().With(dt("2026-12-18"), deadlines.PartialHours, closedEarly)
	got := calc(t, procedural(deadlines.Publication, "2026-12-18", 1), cal)

	assertDate(t, "start", got.StartDate, "2026-12-21")
	assertDate(t, "fatal", got.FatalDate, "2027-01-21")
}

// Suspension Tue 10/03–Wed 11/03. Avail. Mon 09/03 → publication Tue 10/03 (still
// a business day for publication) → counting: 10, 11 suspended; Thu 12(1), Fri
// 13(2), Mon 16(3).
func TestCourtSuspensionStopsCountingButNotPublication(t *testing.T) {
	t.Parallel()
	cal := deadlines.WeekendsOnly().WithLocalCalendar().
		WithRange(dt("2026-03-10"), dt("2026-03-11"), deadlines.DeadlineSuspension, "suspensão de prazos")
	got := calc(t, procedural(deadlines.Availability, "2026-03-09", 3), cal)

	assertDate(t, "publication", *got.PublicationDate, "2026-03-10")
	assertDate(t, "fatal", got.FatalDate, "2026-03-16")
	assertTrue(t, "no court_calendar_missing", !got.HasWarning("court_calendar_missing"))
}

// Avail. Fri 18/12/2026. Federal: 19 Sat, 20/12–06/01 holidays (Art. 62, I) →
// publication Thu 07/01/2027. State: publication Mon 21/12/2026. Both resume
// counting Thu 21/01/2027 → 21, 22, 25, 26, Wed 27/01(5).
func TestFederalJusticeHolidaysChangeThePublicationDate(t *testing.T) {
	t.Parallel()
	federal := calc(t, onCourt(procedural(deadlines.Availability, "2026-12-18", 5), "4.03"), deadlines.National{})
	state := calc(t, onCourt(procedural(deadlines.Availability, "2026-12-18", 5), "8.26"), deadlines.National{})

	assertDate(t, "federal publication", *federal.PublicationDate, "2027-01-07")
	assertDate(t, "state publication", *state.PublicationDate, "2026-12-21")
	assertDate(t, "federal fatal", federal.FatalDate, "2027-01-27")
	assertDate(t, "state fatal", state.FatalDate, "2027-01-27")
	assertTrue(t, "federal has no movable warning", !federal.HasWarning("movable_court_holidays_not_applied"))
	assertTrue(t, "state has the movable warning", state.HasWarning("movable_court_holidays_not_applied"))
}

var substantiveCases = []testCase{
	{
		// 10/03/2026 + 30 calendar days: start excluded → 31 − 10 = 21 days in March, 9 more → Thu 09/04/2026.
		name: "calendar days", basis: "Código Civil, Art. 132, caput",
		req: substantive("2026-03-10", 30, deadlines.Days), fatal: "2026-04-09",
	},
	{
		// 31/01/2027 + 1 month: no 31/02 → "no imediato" → Mon 01/03/2027.
		name: "month-end: 31/01 + 1 month", basis: "Código Civil, Art. 132, §3º",
		req: substantive("2027-01-31", 1, deadlines.Months), fatal: "2027-03-01",
	},
	{
		// 15/01/2027 + 1 month = Mon 15/02/2027 (same day number).
		name: "months end on the same day number", basis: "Código Civil, Art. 132, §3º",
		req: substantive("2027-01-15", 1, deadlines.Months), fatal: "2027-02-15",
	},
	{
		// 29/02/2024 + 1 year: no 29/02/2025 → 01/03/2025 (Sat) → §1º extension → Mon 03/03/2025.
		name: "leap day + 1 year", basis: "Código Civil, Art. 132, §§1º e 3º — TODO(legal) sábados",
		req: substantive("2024-02-29", 1, deadlines.Years), fatal: "2025-03-03",
	},
	{
		// 10/03/2026 + 2 years = Fri 10/03/2028.
		name: "years", basis: "Código Civil, Art. 132, §3º",
		req: substantive("2026-03-10", 2, deadlines.Years), fatal: "2028-03-10",
	},
	{
		// 25/11/2026 + 30 days = Fri 25/12/2026 (Natal) → Sat 26, Sun 27 → Mon 28/12/2026. No Art. 220 suspension.
		name: "end on a national holiday is extended, recess ignored", basis: "Código Civil, Art. 132, §1º; Art. 220 CPC só processual",
		req: substantive("2026-11-25", 30, deadlines.Days), fatal: "2026-12-28",
	},
}

func TestSubstantiveDeadlinesFollowCivilCodeArticle132(t *testing.T) {
	t.Parallel()
	assertCases(t, substantiveCases, deadlines.National{})
}

// Código Civil, Art. 132, §3º: "no imediato, se faltar exata correspondência".
var addMonthsRows = []struct {
	start  string
	months int
	end    string
	exact  bool
}{
	{"2024-01-31", 1, "2024-03-01", false},
	{"2024-01-29", 1, "2024-02-29", true},
	{"2024-02-29", 12, "2025-03-01", false},
	{"2024-02-29", 48, "2028-02-29", true},
	{"2026-08-31", 1, "2026-10-01", false},
	{"2026-11-30", 2, "2027-01-30", true},
}

func TestAddMonthsUsesTheNextDayWhenTheDayNumberIsMissing(t *testing.T) {
	t.Parallel()
	for _, r := range addMonthsRows {
		end, exact, err := deadlines.AddMonths(dt(r.start), r.months)
		if err != nil || end != dt(r.end) || exact != r.exact {
			t.Errorf("AddMonths(%s, %d) = %s %v %v, want %s %v", r.start, r.months, end, exact, err, r.end, r.exact)
		}
	}
}

// TODO(legal): Art. 132 §1º for decadência and weekends — the nominal date stays visible.
func TestSubstantiveExtensionKeepsTheUnextendedDateInAWarning(t *testing.T) {
	t.Parallel()
	got := calc(t, substantive("2026-11-25", 30, deadlines.Days), deadlines.National{})

	assertTrue(t, "extension review", got.HasWarning("substantive_extension_review"))
	assertTrue(t, "ends in recess", got.HasWarning("substantive_ends_in_recess"))
	assertTrue(t, "nominal date", strings.Contains(warningOf(t, got, "substantive_extension_review").Message, "25/12/2026"))
}

func TestInvalidCombinationsAreRejected(t *testing.T) {
	t.Parallel()
	inDays := procedural(deadlines.Publication, "2026-03-02", 5)
	inDays.Unit = deadlines.Days
	rows := []struct {
		req  deadlines.Request
		want error
	}{
		{inDays, deadlines.ErrProceduralRequiresBusinessDays},
		{substantive("2026-03-02", 5, deadlines.BusinessDays), deadlines.ErrSubstantiveRequiresCalendar},
		{doubled(substantive("2026-03-02", 5, deadlines.Days), deadlines.PublicTreasury), deadlines.ErrDoublingRequiresProcedural},
		{procedural(deadlines.Publication, "2026-03-02", 0), deadlines.ErrInvalidLength},
	}
	for _, r := range rows {
		if _, err := deadlines.Calculate(r.req, deadlines.National{}); err != r.want {
			t.Errorf("got %v, want %v", err, r.want)
		}
	}
}

// Art. 229 §2º CPC: no doubling in electronic records — the user chose it, so the
// engine only warns.
func TestDoublingIsExplicitAndWarnsAboutItsConditions(t *testing.T) {
	t.Parallel()
	req := doubled(procedural(deadlines.Publication, "2026-03-06", 5), deadlines.CoPartiesDistinctCounsel)
	got := calc(t, req, deadlines.National{})

	if got.EffectiveLength != 10 {
		t.Errorf("effective length %d", got.EffectiveLength)
	}
	// Fri 06/03 → 9..13 (5), 16..20 (10) → Fri 20/03.
	assertDate(t, "fatal", got.FatalDate, "2026-03-20")
	assertTrue(t, "doubled step", len(stepsOf(got, deadlines.StepDoubled)) > 0)
	assertTrue(t, "mentions electronic records", strings.Contains(warningOf(t, got, "doubled_deadline_conditions").Message, "autos eletrônicos"))
	if single := calc(t, procedural(deadlines.Publication, "2026-03-06", 5), deadlines.National{}); single.EffectiveLength != 5 {
		t.Errorf("undoubled length %d", single.EffectiveLength)
	}
}

// Fatal Tue 24/03/2026; 2 business days back → Mon 23 (1), Fri 20 (2).
func TestSoftDeadlineIsBusinessDaysBeforeAndNeverAfterTheFatalDate(t *testing.T) {
	t.Parallel()
	base := procedural(deadlines.Availability, "2026-03-02", 15)
	assertDate(t, "soft", calc(t, base, deadlines.National{}).SoftDate, "2026-03-20")
	assertDate(t, "zero offset", calc(t, withOffset(base, 0), deadlines.National{}).SoftDate, "2026-03-24")

	// Fatal Mon 23/11/2026; back: Sun, Sat, Fri 20/11 holiday skipped, Thu 19 (1), Wed 18 (2) →
	// before the start day (publication Thu 19/11) → clamped to 19/11 with a warning.
	short := calc(t, procedural(deadlines.Publication, "2026-11-19", 1), deadlines.National{})
	assertDate(t, "clamped soft", short.SoftDate, "2026-11-19")
	assertTrue(t, "clamp warning", short.HasWarning("soft_deadline_clamped"))
}

// Property: for every trigger day of 2026 and any offset, soft ≤ fatal.
func TestSoftDeadlineNeverAfterFatalForEveryDayOf2026(t *testing.T) {
	t.Parallel()
	for day := dt("2026-01-01"); day.Year == 2026; day = day.AddDays(1) {
		for _, offset := range []int{0, 2, 5, 30} {
			got := calc(t, withOffset(procedural(deadlines.Availability, day.String(), 5), offset), deadlines.National{})
			if got.SoftDate.After(got.FatalDate) || !got.FatalDate.After(day) {
				t.Fatalf("%s offset %d: soft %s fatal %s", day, offset, got.SoftDate, got.FatalDate)
			}
		}
	}
}

// Fri 04/09/2026 availability, Mon 07/09 holiday.
func TestCalculationTrailExplainsEachStep(t *testing.T) {
	t.Parallel()
	got := calc(t, procedural(deadlines.Availability, "2026-09-04", 3), deadlines.National{})

	holiday := stepOn(t, got, "2026-09-07")
	assertTrue(t, "skipped holiday", holiday.Kind == deadlines.StepSkipped && strings.Contains(holiday.Description, "Independência"))
	assertTrue(t, "holiday basis", strings.Contains(*holiday.LegalBasis, "Lei 662/1949"))
	publication := stepsOf(got, deadlines.StepPublication)[0]
	assertDate(t, "publication", publication.Date, "2026-09-08")
	assertTrue(t, "publication basis", strings.Contains(*publication.LegalBasis, "Art. 224 §2º"))
	assertDate(t, "fatal step", stepsOf(got, deadlines.StepFatal)[0].Date, got.FatalDate.String())

	// Recess is a single step, not 32 lines.
	recess := calc(t, procedural(deadlines.Availability, "2026-12-14", 15), deadlines.National{})
	if n := len(stepsOf(recess, deadlines.StepSuspended)); n != 1 {
		t.Errorf("recess steps = %d", n)
	}
}

func stepOn(t *testing.T, c deadlines.Calculation, day string) deadlines.Step {
	t.Helper()
	for _, s := range c.Trail {
		if s.Date == dt(day) {
			return s
		}
	}
	t.Fatalf("no trail step on %s", day)

	return deadlines.Step{}
}

func TestMissingCourtCalendarWarnsThatTheDateIsConservative(t *testing.T) {
	t.Parallel()
	req := procedural(deadlines.Publication, "2026-03-06", 5)
	message := warningOf(t, calc(t, req, deadlines.National{}), "court_calendar_missing").Message
	for _, part := range []string{"não configurado", "mais cedo", "Art. 220"} {
		assertTrue(t, "message has "+part, strings.Contains(message, part))
	}
	configured := deadlines.NationalFixture().WithLocalCalendar()
	assertTrue(t, "configured calendar is silent", !calc(t, req, configured).HasWarning("court_calendar_missing"))
}
