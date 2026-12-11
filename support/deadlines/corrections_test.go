package deadlines_test

// Deadline engine corrections from the #81 legal review (#98), one test group per
// item. Every expected date was derived by hand from a printed calendar, never by
// running the engine; the counting is in each test's comment.

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// Item 1: Lei 5.010/1966 Art. 62 "inclusive nos Tribunais Superiores".
//
// Carnaval 2026: Easter Sun 05/04/2026 − 48 = Mon 16/02, − 47 = Tue 17/02 (Art. 62,
// III). Published Thu 12/02/2026, 5 business days.
//
//	Art. 62 applies: Fri 13 (1), Mon 16 and Tue 17 skipped, Wed 18 (2), Thu 19 (3),
//	  Fri 20 (4), Mon 23/02 (5).
//	Art. 62 does not apply: Fri 13 (1), Mon 16 (2), Tue 17 (3), Wed 18 (4), Thu 19/02 (5).
var art62Rows = [][3]string{
	{"5.00", "2026-02-23", "TST"},
	{"3.00", "2026-02-23", "STJ"},
	{"6.00", "2026-02-23", "TSE"},
	{"7.00", "2026-02-23", "STM"},
	{"4.03", "2026-02-23", "TRF3 (unchanged)"},
	{"1.00", "2026-02-23", "STF since rule 2026-12-04.7 (#81 round 2, H4)"},
	{"5.02", "2026-02-19", "TRT2 is not a Tribunal Superior"},
	{"8.26", "2026-02-19", "TJSP without a local calendar"},
}

func TestArt62AppliesToTheHigherCourtsAndTheSTFButNotToRegionalCourts(t *testing.T) {
	t.Parallel()
	for _, row := range art62Rows {
		got := calc(t, proceduralAt(deadlines.Publication, "2026-02-12", 5, row[0]), deadlines.National{})
		assertDate(t, row[2], got.FatalDate, row[1])
		if got.RuleVersion != deadlines.RuleVersion {
			t.Errorf("%s rule version %s", row[2], got.RuleVersion)
		}
	}
	tst := calc(t, proceduralAt(deadlines.Publication, "2026-02-12", 5, "5.00"), deadlines.National{})
	assertTrue(t, "TST has no movable warning", !tst.HasWarning("movable_court_holidays_not_applied"))
	carnaval := stepOn(t, tst, "2026-02-16")
	assertTrue(t, "Carnaval basis", strings.Contains(*carnaval.LegalBasis, "Art. 62, III"))
	assertTrue(t, "Carnaval label", strings.Contains(carnaval.Description, "Tribunais Superiores"))
	trt := calc(t, proceduralAt(deadlines.Publication, "2026-02-12", 5, "5.02"), deadlines.National{})
	assertTrue(t, "TRT has the movable warning", trt.HasWarning("movable_court_holidays_not_applied"))
}

func TestArt62CourtPredicate(t *testing.T) {
	t.Parallel()
	for _, code := range []string{"4.03", "3.00", "5.00", "6.00", "7.00", "1.00"} {
		assertTrue(t, code+" observes Art. 62", court(code).ObservesFederalJusticeHolidays())
	}
	for _, code := range []string{"5.02", "6.26", "7.01", "8.26", "9.13"} {
		assertTrue(t, code+" does not observe Art. 62", !court(code).ObservesFederalJusticeHolidays())
	}
	assertTrue(t, "unknown court", !courtref.Ref{}.ObservesFederalJusticeHolidays())
	assertTrue(t, "TST is higher", court("5.00").IsHigherCourt())
	assertTrue(t, "TRF3 is not higher", !court("4.03").IsHigherCourt())
}

// Item 4: doubling warnings (Arts. 180, 183, 186, 229 CPC; Lei 10.259/2001 Art. 9º;
// Lei 12.153/2009 Art. 7º).
//
// Published Mon 02/03/2026, 15 → 30 business days (Art. 183 CPC), national
// calendar: March 3–6 (4), 9–13 (9), 16–20 (14), 23–27 (19), 30–31 (21), April 1
// (22), 2 (23), 3 (24), 6–10 (29), Mon 13/04/2026 (30).
func TestDoublingWarningsNameEveryStatutoryException(t *testing.T) {
	t.Parallel()
	req := doubled(proceduralAt(deadlines.Publication, "2026-03-02", 15, "8.26"), deadlines.PublicTreasury)
	treasury := calc(t, req, deadlines.National{})
	if treasury.EffectiveLength != 30 {
		t.Errorf("doubled exactly once: %d", treasury.EffectiveLength)
	}
	assertDate(t, "fatal", treasury.FatalDate, "2026-04-13")

	conditions := warningOf(t, treasury, "doubled_deadline_conditions").Message
	for _, want := range []string{
		"Art. 183 §2º", "Art. 535 CPC", "Art. 910 CPC", "Lei 12.016/2009",
		// #103, I2: the legal bans and the case-law ban are told apart.
		"vedação legal expressa (Leis 10.259/2001 art. 9º e 12.153/2009 art. 7º",
		"controle concentrado de constitucionalidade há vedação jurisprudencial",
	} {
		assertTrue(t, "conditions mention "+want, strings.Contains(conditions, want))
	}
}

func TestDoublingNeverStacks(t *testing.T) {
	t.Parallel()
	req := doubled(proceduralAt(deadlines.Publication, "2026-03-02", 15, "8.26"), deadlines.PublicTreasury)
	stacking := warningOf(t, calc(t, req, deadlines.National{}), "doubling_does_not_stack").Message
	assertTrue(t, "stacking text", strings.Contains(stacking, "uma única vez") && strings.Contains(stacking, "nunca são dobrados"))
}

// Art. 229: no doubling in electronic records (§2º) nor, by case law, in the
// Juizados Especiais.
func TestDoublingWarningsForCoPartiesAndNoWarningsWithoutDoubling(t *testing.T) {
	t.Parallel()
	req := doubled(proceduralAt(deadlines.Publication, "2026-03-06", 5, "8.26"), deadlines.CoPartiesDistinctCounsel)
	co := calc(t, req, deadlines.National{})
	message := warningOf(t, co, "doubled_deadline_conditions").Message
	for _, want := range []string{"autos eletrônicos", "Juizados Especiais", "Lei 9.099/1995 (vedação jurisprudencial", "§2º, vedação legal"} {
		assertTrue(t, "co-parties mention "+want, strings.Contains(message, want))
	}
	assertTrue(t, "stacking warning", co.HasWarning("doubling_does_not_stack"))

	plain := calc(t, proceduralAt(deadlines.Publication, "2026-03-06", 5, "8.26"), deadlines.National{})
	assertTrue(t, "no doubling warnings", !plain.HasWarning("doubled_deadline_conditions") && !plain.HasWarning("doubling_does_not_stack"))
}

func TestDoublingIsNeverAppliedToSubstantiveDeadlines(t *testing.T) {
	t.Parallel()
	req := substantiveDays("2026-03-02", 120, "8.26")
	req.DoubledReason = deadlines.PublicTreasury
	_, err := deadlines.Calculate(req, deadlines.National{})
	if err != deadlines.ErrDoublingRequiresProcedural || !strings.Contains(err.Error(), "nunca são dobrados") {
		t.Errorf("error = %v", err)
	}
}

// Item 3: substantive deadlines ending in 20/12–20/01 (Art. 220 CPC covers
// procedural deadlines only).
var recessRows = [][3]string{
	// 25/11/2026 + 30: 5 days left in November, 25 in December → Fri 25/12 (Natal) → Mon 28/12/2026.
	{"2026-11-25", "2026-12-28", "substantive_ends_in_recess"},
	// 07/12/2026 + 30: 24 days left in December, 6 in January → Wed 06/01/2027 (last day of the closed period).
	{"2026-12-07", "2027-01-06", "substantive_ends_in_recess"},
	// 12/12/2026 + 30: 19 days left in December, 11 in January → Mon 11/01/2027 (courts open).
	{"2026-12-12", "2027-01-11", "substantive_ends_in_january_suspension"},
	// 21/12/2026 + 30: 10 days left in December, 20 in January → Wed 20/01/2027 (last day of Art. 220).
	{"2026-12-21", "2027-01-20", "substantive_ends_in_january_suspension"},
}

func TestSubstantiveRecessWarningSeparatesClosedCourtsFromOpenCourts(t *testing.T) {
	t.Parallel()
	for _, row := range recessRows {
		got := calc(t, substantiveDays(row[0], 30, "8.26"), deadlines.National{})
		assertDate(t, row[0], got.FatalDate, row[1])
		other := "substantive_ends_in_january_suspension"
		if row[2] == other {
			other = "substantive_ends_in_recess"
		}
		assertTrue(t, row[0]+" has "+row[2], got.HasWarning(row[2]))
		assertTrue(t, row[0]+" lacks "+other, !got.HasWarning(other))
	}
	open := calc(t, substantiveDays("2026-12-12", 30, "8.26"), deadlines.National{})
	assertTrue(t, "exact day", strings.Contains(warningOf(t, open, "substantive_ends_in_january_suspension").Message, "dia exato"))

	// 21/01/2027 is outside both periods: 22/12/2026 + 30 → Thu 21/01/2027, no recess warning.
	after := calc(t, substantiveDays("2026-12-22", 30, "8.26"), deadlines.National{})
	assertDate(t, "after", after.FatalDate, "2027-01-21")
	assertTrue(t, "no recess warnings", !after.HasWarning("substantive_ends_in_recess") && !after.HasWarning("substantive_ends_in_january_suspension"))
}

// Item 2: judicial vs extrajudicial substantive deadlines (Código Civil Art. 132
// §1º; Art. 975 §1º CPC).
//
// 12/07/2026 + 30 days: 19 days left in July, 11 in August → Tue 11/08/2026, an
// Art. 62 IV day at the TRF3 (court only, not a civil holiday). Extrajudicial: not
// extended → Tue 11/08/2026. Judicial: extended → Wed 12/08/2026.
func TestCourtOnlyDayExtendsJudicialButNotExtrajudicial(t *testing.T) {
	t.Parallel()
	base := substantiveDays("2026-07-12", 30, "4.03")
	extra := calc(t, natureOf(base, deadlines.Extrajudicial), deadlines.National{})
	assertDate(t, "extrajudicial", extra.FatalDate, "2026-08-11")
	assertTrue(t, "keeps nominal date", strings.Contains(warningOf(t, extra, "extrajudicial_court_day_not_extended").Message, "11/08/2026"))
	assertTrue(t, "no judicial warning", !extra.HasWarning("judicial_substantive_extension"))

	judicial := calc(t, natureOf(base, deadlines.Judicial), deadlines.National{})
	assertDate(t, "judicial", judicial.FatalDate, "2026-08-12")
	assertTrue(t, "Art. 975", strings.Contains(warningOf(t, judicial, "judicial_substantive_extension").Message, "Art. 975, §1º"))

	// Unset nature = judicial (every substantive deadline stored before this rule): same date as above.
	assertDate(t, "legacy", calc(t, base, deadlines.National{}).FatalDate, "2026-08-12")
}

// 25/11/2026 + 30 → Fri 25/12/2026 (Natal, civil holiday) at the TRF3.
//
//	Extrajudicial: Sat 26 and Sun 27 skipped; Mon 28/12 is an Art. 62 I day (court
//	  only) → Mon 28/12/2026.
//	Judicial: 26, 27 weekend; 28/12–06/01 Art. 62 I (01/01 is also national) → Thu 07/01/2027.
func TestNationalHolidayExtensionDiffersByNatureAtTheTRF3(t *testing.T) {
	t.Parallel()
	base := substantiveDays("2026-11-25", 30, "4.03")
	extra := calc(t, natureOf(base, deadlines.Extrajudicial), deadlines.National{})
	assertDate(t, "extrajudicial", extra.FatalDate, "2026-12-28")
	assertTrue(t, "extension review", extra.HasWarning("substantive_extension_review"))
	assertTrue(t, "recess text", strings.Contains(warningOf(t, extra, "substantive_ends_in_recess").Message, "Prazo extrajudicial"))

	judicial := calc(t, natureOf(base, deadlines.Judicial), deadlines.National{})
	assertDate(t, "judicial", judicial.FatalDate, "2027-01-07")
	// Extended into January: the "ends on the exact day" warning would contradict the extension.
	assertTrue(t, "no january warning", !judicial.HasWarning("substantive_ends_in_january_suspension"))
	assertTrue(t, "judicial warning", judicial.HasWarning("judicial_substantive_extension"))
}

// TJSP 2026 court calendar: Thu 09/07 Data Magna (holiday entry) and Fri 10/07 no
// court business. 10/06/2026 + 30: 20 days left in June, 10 in July → Fri
// 10/07/2026. Extrajudicial: no court business is court only → Fri 10/07/2026,
// with a warning. Judicial: Sat 11, Sun 12 → Mon 13/07/2026.
func TestCourtCalendarClosuresExtendJudicialDeadlinesOnly(t *testing.T) {
	t.Parallel()
	tjsp := calendarOf(
		entry("data-magna", deadlines.EntryHoliday, "2026-07-09", "2026-07-09", "Data Magna"),
		entry("ponte", deadlines.EntryNoCourtBusiness, "2026-07-10", "2026-07-10", "Suspensão do expediente"))
	base := substantiveDays("2026-06-10", 30, "8.26")
	extra := calcOn(t, tjsp, natureOf(base, deadlines.Extrajudicial))
	assertDate(t, "extrajudicial", extra.FatalDate, "2026-07-10")
	assertTrue(t, "court-day warning", extra.HasWarning("extrajudicial_court_day_not_extended"))
	assertDate(t, "judicial", calcOn(t, tjsp, natureOf(base, deadlines.Judicial)).FatalDate, "2026-07-13")

	// A court-calendar holiday may also be a state civil holiday (Data Magna, 09/07); the engine cannot tell, so the
	// extrajudicial date stays on the earlier day and the warning says to check. 09/06/2026 + 30 → Thu 09/07/2026.
	magna := calcOn(t, tjsp, natureOf(substantiveDays("2026-06-09", 30, "8.26"), deadlines.Extrajudicial))
	assertDate(t, "data magna", magna.FatalDate, "2026-07-09")
	assertTrue(t, "check civil holiday", strings.Contains(warningOf(t, magna, "extrajudicial_court_day_not_extended").Message, "feriado civil estadual"))
}

// Weekends and national holidays still extend an extrajudicial deadline:
// 29/02/2024 + 1 year → Sat 01/03/2025 → Mon 03/03/2025.
func TestWeekendsStillExtendAnExtrajudicialDeadline(t *testing.T) {
	t.Parallel()
	req := natureOf(substantiveDays("2024-02-29", 1, "8.26"), deadlines.Extrajudicial)
	req.Unit = deadlines.Years
	assertDate(t, "fatal", calc(t, req, deadlines.National{}).FatalDate, "2025-03-03")
}

// Owner decision 2026-12-03: a court-calendar holiday marked as a civil holiday
// (state or municipal law) extends an extrajudicial substantive deadline (Código
// Civil Art. 132 §1º); a court-only one still never does.
//
// 09/06/2026 + 30 → Thu 09/07/2026, Data Magna (Lei estadual SP 9.497/1997),
// marked civil: extended. Fri 10/07 is a court-only closure, which does not extend
// an extrajudicial deadline → Fri 10/07/2026.
func TestACivilHolidayEntryExtendsAnExtrajudicialDeadline(t *testing.T) {
	t.Parallel()
	tjsp := calendarOf(
		civilEntry("data-magna", "2026-07-09", "Data Magna"),
		entry("ponte", deadlines.EntryNoCourtBusiness, "2026-07-10", "2026-07-10", "Suspensão do expediente"))
	req := natureOf(substantiveDays("2026-06-09", 30, "8.26"), deadlines.Extrajudicial)
	assertDate(t, "fatal", calcOn(t, tjsp, req).FatalDate, "2026-07-10")
}

// A court-wide holiday and a civil holiday of the unit on the same day (Corpus
// Christi, Thu 04/06/2026): the civil one wins. 05/05/2026 + 30 → Thu 04/06/2026 →
// Fri 05/06/2026. Without the civil entry the same deadline stays on Thu 04/06
// (court-only), with the warning.
func TestACivilHolidayWinsOverACourtOnlyHolidayOnTheSameDay(t *testing.T) {
	t.Parallel()
	corpus := entry("corpus-tribunal", deadlines.EntryHoliday, "2026-06-04", "2026-06-04", "Corpus Christi")
	req := natureOf(substantiveDays("2026-05-05", 30, "8.26"), deadlines.Extrajudicial)

	both := calcOn(t, calendarOf(corpus, civilEntry("corpus-sp", "2026-06-04", "Corpus Christi (São Paulo)")), req)
	assertDate(t, "civil wins", both.FatalDate, "2026-06-05")
	assertTrue(t, "no court-day warning", !both.HasWarning("extrajudicial_court_day_not_extended"))

	only := calcOn(t, calendarOf(corpus), req)
	assertDate(t, "court only", only.FatalDate, "2026-06-04")
	assertTrue(t, "court-day warning", only.HasWarning("extrajudicial_court_day_not_extended"))
}

// Item 5: electronic citation confirmed (CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20
// §§1º and 3º-B). TJSP 2026 court days around Easter (Provimento CSM nº
// 2.813/2025): Thu 02/04 and Fri 03/04/2026.
func tjspEaster2026() *deadlines.CourtCalendar {
	return calendarOf(
		entry("quinta-santa", deadlines.EntryNoCourtBusiness, "2026-04-02", "2026-04-02", "Quinta-feira Santa"),
		entry("sexta-santa", deadlines.EntryHoliday, "2026-04-03", "2026-04-03", "Sexta-feira Santa"))
}

// Confirmed Mon 09/03/2026. Business days after it: Tue 10 (1), Wed 11 (2), Thu 12
// (3), Fri 13 (4) = excluded start day, Mon 16/03 (5) = first counted day (earlier
// reading). 15 days at the TJSP: 16–20 (5), 23–27 (10), Mon 30 (11), Tue 31 (12),
// Wed 01/04 (13), Thu 02 and Fri 03 court days skipped, Mon 06/04 (14), Tue
// 07/04/2026 (15). (The literal reading would end one business day later, 08/04.)
func TestElectronicCitationConfirmedCountsFromTheFifthBusinessDay(t *testing.T) {
	t.Parallel()
	req := proceduralAt(deadlines.ElectronicCitationConfirmed, "2026-03-09", 15, "8.26")
	tjsp := calcOn(t, tjspEaster2026(), req)
	assertDate(t, "start", tjsp.StartDate, "2026-03-13")
	assertDate(t, "fatal", tjsp.FatalDate, "2026-04-07")
	message := warningOf(t, tjsp, "electronic_citation_reading").Message
	assertTrue(t, "reading text", strings.Contains(message, "16/03/2026") && strings.Contains(message, "leitura literal"))
	basis := "Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B"
	found := false
	for _, s := range tjsp.Trail {
		found = found || (s.LegalBasis != nil && *s.LegalBasis == basis)
	}
	assertTrue(t, "citation basis in trail", found)

	// Without the TJSP calendar: … Wed 01/04 (13), Thu 02/04 (14), Fri 03/04/2026 (15).
	assertDate(t, "national", calc(t, req, deadlines.National{}).FatalDate, "2026-04-03")
}

// Confirmed on Sat 07/03/2026 → considered Mon 09/03 (Res. 455 Art. 20 §1º) → same
// result as above.
func TestElectronicCitationConfirmedOnASaturdayCountsFromMonday(t *testing.T) {
	t.Parallel()
	req := proceduralAt(deadlines.ElectronicCitationConfirmed, "2026-03-07", 15, "8.26")
	got := calcOn(t, tjspEaster2026(), req)
	assertDate(t, "start", got.StartDate, "2026-03-13")
	assertDate(t, "fatal", got.FatalDate, "2026-04-07")
}

// Item 6: system outages (Res. CNJ 185/2013 Art. 11, "ou"; Res. CNJ 455/2022 Art.
// 8º; Lei 11.419/2006 Art. 10 §2º).
//
// Published Thu 05/03/2026, 5 business days at the TJSP: Fri 06 (1), Mon 09 (2),
// Tue 10 (3), Wed 11 (4), Thu 12/03/2026 (5) = end day. A qualifying outage on
// 12/03 moves it to Fri 13/03/2026.
func outageFatal(t *testing.T, entries ...deadlines.LocalEntry) deadlines.Calculation {
	t.Helper()

	return calcOn(t, calendarOf(entries...), proceduralAt(deadlines.Publication, "2026-03-05", 5, "8.26"))
}

func TestAnOutageBetween23hAnd24hExtendsWithTheReadingWarning(t *testing.T) {
	t.Parallel()
	late := outageFatal(t, outageEntry("2026-03-12", lateNight()))
	assertDate(t, "late night", late.FatalDate, "2026-03-13")
	assertTrue(t, "reading warning", strings.Contains(warningOf(t, late, "outage_extension_reading").Message, "12/03/2026"))
}

func TestAnOutageUnderSixtyMinutesDoesNotExtend(t *testing.T) {
	t.Parallel()
	short := outageFatal(t, outageEntry("2026-03-12", minutes(45)))
	assertDate(t, "45 minutes", short.FatalDate, "2026-03-12")
	assertTrue(t, "says why", strings.Contains(warningOf(t, short, "outage_not_qualifying").Message, "45 min"))
	// Exactly 60 minutes is not "superior a 60" → 12/03. 61 minutes → 13/03.
	assertDate(t, "60 minutes", outageFatal(t, outageEntry("2026-03-12", minutes(60))).FatalDate, "2026-03-12")
	assertDate(t, "61 minutes", outageFatal(t, outageEntry("2026-03-12", minutes(61))).FatalDate, "2026-03-13")
}

func TestAnOutageThatQualifiesUnderBothReadingsOrByCourtActHasNoReadingWarning(t *testing.T) {
	t.Parallel()
	// A court act grants the extension even for 10 minutes → 13/03, no "e" warning.
	act := outageFatal(t, outageEntry("2026-03-12", &deadlines.Outage{DaytimeMinutes: 10, ExtensionGranted: true}))
	assertDate(t, "act", act.FatalDate, "2026-03-13")
	assertTrue(t, "act has no reading warning", !act.HasWarning("outage_extension_reading"))
	// Both conditions (90 minutes and 23h–24h) → 13/03 under either reading, so no warning.
	both := outageFatal(t, outageEntry("2026-03-12", &deadlines.Outage{DaytimeMinutes: 90, LateNight: true}))
	assertDate(t, "both", both.FatalDate, "2026-03-13")
	assertTrue(t, "both has no reading warning", !both.HasWarning("outage_extension_reading"))
	// An entry recorded before #98 (no details) keeps its effect: treated as granted → 13/03.
	legacy := outageFatal(t, outageEntry("2026-03-12", nil))
	assertDate(t, "legacy", legacy.FatalDate, "2026-03-13")
	assertTrue(t, "legacy is silent", !legacy.HasWarning("outage_extension_reading") && !legacy.HasWarning("outage_not_qualifying"))
}

// Lei 11.419/2006 Art. 10 §2º: extended "para o primeiro dia útil seguinte à
// resolução do problema". End day Thu 12/03/2026 (as above).
func TestConsecutiveOutageDaysExtendToTheFirstDayWithoutAQualifyingOutage(t *testing.T) {
	t.Parallel()
	// 12/03 (23h–24h) and Fri 13/03 (act grants) → Sat, Sun → Mon 16/03/2026.
	two := outageFatal(t, outageEntry("2026-03-12", lateNight()), outageEntry("2026-03-13", granted()))
	assertDate(t, "two days", two.FatalDate, "2026-03-16")
	// 12/03 qualifies, 13/03 only 45 minutes (does not qualify) → Fri 13/03/2026.
	one := outageFatal(t, outageEntry("2026-03-12", lateNight()), outageEntry("2026-03-13", minutes(45)))
	assertDate(t, "one day", one.FatalDate, "2026-03-13")
	assertTrue(t, "non-qualifying warning", one.HasWarning("outage_not_qualifying"))
}

// Item 7: an outage that postpones the start day (Art. 224 §1º CPC) also shows the
// earlier fatal date.
//
// Published Fri 27/11/2026 with a qualifying outage (eproc 08h00–10h40, 160
// minutes) → start day Mon 30/11 (excluded): Tue 01/12 (1), Wed 02 (2), Thu 03 (3),
// Fri 04 (4), Mon 07/12/2026 (5). Without the postponement: start Fri 27/11 → Mon
// 30/11 (1), 01, 02, 03, Fri 04/12/2026 (5).
func TestAnOutageOnTheStartDayShowsTheEarlierFatalDate(t *testing.T) {
	t.Parallel()
	req := proceduralAt(deadlines.Publication, "2026-11-27", 5, "8.26")
	got := calcOn(t, calendarOf(outageEntry("2026-11-27", minutes(160))), req)
	assertDate(t, "start", got.StartDate, "2026-11-30")
	assertDate(t, "fatal", got.FatalDate, "2026-12-07")
	message := warningOf(t, got, "start_postponed_by_outage").Message
	assertTrue(t, "both dates", strings.Contains(message, "04/12/2026") && strings.Contains(message, "07/12/2026"))
	if got.RuleVersion != deadlines.RuleVersion {
		t.Errorf("rule version %s", got.RuleVersion)
	}

	// An entry recorded before #98 (treated as granted) postpones the same way and shows the same alternative.
	legacy := calcOn(t, calendarOf(outageEntry("2026-11-27", nil)), req)
	assertDate(t, "legacy", legacy.FatalDate, "2026-12-07")
	assertTrue(t, "legacy alternative", strings.Contains(warningOf(t, legacy, "start_postponed_by_outage").Message, "04/12/2026"))
}

func TestPartialHoursAndShortOutagesOnTheStartDay(t *testing.T) {
	t.Parallel()
	req := proceduralAt(deadlines.Publication, "2026-11-27", 5, "8.26")
	// Partial hours on the start day also postpone it (Art. 224 §1º), but item 7 is about outages only.
	partial := calcOn(t, calendarOf(entry("cinzas", deadlines.EntryPartialHours, "2026-11-27", "2026-11-27", "Expediente a partir das 13h")), req)
	assertDate(t, "partial", partial.FatalDate, "2026-12-07")
	assertTrue(t, "partial has no outage warning", !partial.HasWarning("start_postponed_by_outage"))

	// A non-qualifying outage (45 minutes) does not postpone the start: fatal Fri 04/12/2026.
	short := calcOn(t, calendarOf(outageEntry("2026-11-27", minutes(45))), req)
	assertDate(t, "short", short.FatalDate, "2026-12-04")
	assertTrue(t, "short is silent about the start", !short.HasWarning("start_postponed_by_outage") && short.HasWarning("outage_not_qualifying"))
}
