package deadlines_test

// Deadline engine, #81 round 2 (#103 and #104), one test group per decision. Every
// expected date was derived by hand from a printed calendar, never by running the
// engine; the counting is in each test's comment. Where Gemini's own example gives
// another date, the comment says so: the rule is followed as stated and the
// difference is reported.
//
// The TJSP fixture below transcribes the seeded 2026–2027 TJSP days (Provimentos
// CSM 2.813/2025 and 2.850/2026) the examples touch.

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// r2 is a round-2 request: no internal-target offset.
func r2(kind deadlines.TriggerKind, trigger string, length int, code string) deadlines.Request {
	return withOffset(proceduralAt(kind, trigger, length, code), 0)
}

func backwardReq(event string, length int, code string) deadlines.Request {
	return r2(deadlines.BackwardFromEvent, event, length, code)
}

type fixtureRow struct {
	key, from, to, title string
	kind                 deadlines.EntryType
}

// tjspRows are the TJSP 2026–2027 days used below, as seeded.
var tjspRows = []fixtureRow{
	{"tjsp-2026-12-07", "2026-12-07", "2026-12-07", "suspensão do expediente", deadlines.EntryNoCourtBusiness},
	{"tjsp-2026-dia-da-justica", "2026-12-08", "2026-12-08", "Dia da Justiça", deadlines.EntryNoCourtBusiness},
	{"tjsp-2026-recesso", "2026-12-20", "2026-12-31", "Recesso forense", deadlines.EntryRecess},
	{"tjsp-2027-recesso", "2027-01-01", "2027-01-06", "Recesso forense", deadlines.EntryRecess},
	{"tjsp-2027-carnaval-seg", "2027-02-08", "2027-02-08", "Carnaval", deadlines.EntryNoCourtBusiness},
	{"tjsp-2027-carnaval-ter", "2027-02-09", "2027-02-09", "Carnaval", deadlines.EntryNoCourtBusiness},
	{"tjsp-2027-cinzas", "2027-02-10", "2027-02-10", "Quarta-feira de Cinzas — a partir das 13h", deadlines.EntryPartialHours},
	{"tjsp-2027-quinta-santa", "2027-03-25", "2027-03-25", "Quinta-feira Santa", deadlines.EntryNoCourtBusiness},
	{"tjsp-2027-sexta-paixao", "2027-03-26", "2027-03-26", "Sexta-feira da Paixão", deadlines.EntryHoliday},
}

// tjsp is the fixture plus, when capital is set, the City of São Paulo's
// 25/01/2027 (Lei municipal 14.485/2007).
func tjsp(capital bool) *deadlines.CourtCalendar {
	var entries []deadlines.LocalEntry
	for _, r := range tjspRows {
		e := entry(r.key, r.kind, r.from, r.to, r.title)
		e.LegalBasis = "calendário de teste"
		entries = append(entries, e)
	}
	if capital {
		entries = append(entries, entry("tjsp-2027-sp-aniversario", deadlines.EntryHoliday, "2027-01-25", "2027-01-25", "Fundação da Cidade de São Paulo"))
	}

	return deadlines.NewCourtCalendar(entries, []int{2026, 2027})
}

func TestRuleVersionIsBumpedForRoundTwo(t *testing.T) {
	t.Parallel()
	if deadlines.RuleVersion != "2026-12-04.7" {
		t.Errorf("rule version %s", deadlines.RuleVersion)
	}
}

// I5: CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B ("começa a correr no quinto
// dia útil seguinte à confirmação").
//
// Confirmed Mon 08/03/2027, 15 days at the TJSP. Business days after it: Tue 09
// (1), Wed 10 (2), Thu 11 (3), Fri 12 (4), Mon 15/03 (5) = first counted day.
// Counting: 15 (1), 16 (2), 17 (3), 18 (4), 19 (5), 22 (6), 23 (7), 24 (8); Thu
// 25/03 (Quinta-feira Santa, no court business) and Fri 26/03 (Sexta-feira da
// Paixão) skipped; 29 (9), 30 (10), 31 (11), 01/04 (12), 02 (13), 05 (14), Tue
// 06/04/2027 (15). Gemini's example says Mon 05/04/2027: it skips 26/03 but not the
// TJSP's Quinta-feira Santa (25/03). Reported.
func TestElectronicCitationGeminiExampleOne(t *testing.T) {
	t.Parallel()
	req := r2(deadlines.ElectronicCitationConfirmed, "2027-03-08", 15, "8.26")
	got := calcOn(t, tjsp(false), req)
	assertDate(t, "start", got.StartDate, "2027-03-12")
	assertDate(t, "fatal", got.FatalDate, "2027-04-06")
	message := warningOf(t, got, "electronic_citation_reading").Message
	assertTrue(t, "reading text", strings.Contains(message, "15/03/2027") && strings.Contains(message, "leitura literal"))
	assertTrue(t, "fifth day is not suspended", !got.HasWarning("electronic_citation_fifth_day_suspended"))

	// National calendar only (no Quinta-feira Santa): … 24 (8), 25 (9), 26 (10), 29 (11), 30 (12), 31 (13),
	// 01/04 (14), Fri 02/04/2027 (15).
	assertDate(t, "national", calc(t, req, deadlines.National{}).FatalDate, "2027-04-02")
}

// Confirmed Mon 14/12/2026, 15 days, City of São Paulo. Business days after it: Tue
// 15 (1), Wed 16 (2), Thu 17 (3), Fri 18 (4). The TJSP recess (20/12–06/01, RITJSP
// Art. 116 §2º) has no court business, so the 5th business day is Thu 07/01/2027,
// inside the Art. 220 suspension (20/12–20/01): counting starts on the first
// business day after it, Thu 21/01/2027 (the same first counted day as Gemini's,
// who took 21/12 as the 5th). Counting: 21 (1), 22 (2); Mon 25/01 (São Paulo's
// anniversary) skipped; 26 (3), 27 (4), 28 (5), 29 (6), 01/02 (7), 02 (8), 03 (9), 04
// (10), 05 (11); Mon 08 and Tue 09/02 (Carnaval, no court business) skipped; Wed
// 10/02 (12; reduced hours count mid-period, Art. 224 §1º), 11 (13), 12 (14), Mon
// 15/02/2027 (15). Gemini's example says Thu 11/02/2027: it does not skip the
// TJSP's Carnaval. Reported.
func TestElectronicCitationGeminiExampleTwoInTheCityOfSaoPaulo(t *testing.T) {
	t.Parallel()
	req := r2(deadlines.ElectronicCitationConfirmed, "2026-12-14", 15, "8.26/1")
	got := calcOn(t, tjsp(true), req)
	assertDate(t, "fatal", got.FatalDate, "2027-02-15")
	assertDate(t, "first counted", stepsOf(got, deadlines.StepCounted)[0].Date, "2027-01-21")
	message := warningOf(t, got, "electronic_citation_fifth_day_suspended").Message
	assertTrue(t, "names both days", strings.Contains(message, "07/01/2027") && strings.Contains(message, "21/01/2027"))
}

// #103, I5 (rule 2026-12-04.3). Confirmed Tue 02/02/2027 at the TJSP. Business
// days: Wed 03 (1), Thu 04 (2), Fri 05 (3); Mon 08 and Tue 09 (Carnaval) skipped;
// Wed 10/02 (4, reduced hours). The 5th, Thu 11/02, is the first counted day: 11
// (1), 12 (2), 15 (3), 16 (4), Wed 17/02/2027 (5). Before this rule the reduced
// hours protracted the 4th day to Thu 11/02 (Art. 224 §1º) and the fatal date was
// Thu 18/02/2027, one business day later.
func TestElectronicCitationFourthBusinessDayIsNeverProtracted(t *testing.T) {
	t.Parallel()
	got := calcOn(t, tjsp(false), r2(deadlines.ElectronicCitationConfirmed, "2027-02-02", 5, "8.26"))
	assertDate(t, "start", got.StartDate, "2027-02-10")
	assertDate(t, "fatal", got.FatalDate, "2027-02-17")
	assertTrue(t, "no postponement", len(stepsOf(got, deadlines.StepPostponed)) == 0)
}

// I8: Art. 224 §1º CPC, reduced hours on the end day.
//
// Published Wed 03/02/2027 at the TJSP, 3 business days: Thu 04 (1), Fri 05 (2);
// Mon 08 and Tue 09 (Carnaval) skipped; Wed 10/02 (3) has reduced hours (from 13h) →
// end day protracted to Thu 11/02/2027 (Art. 224 §1º).
func TestReducedHoursOnTheEndDayRecommendTheOriginalDate(t *testing.T) {
	t.Parallel()
	got := calcOn(t, tjsp(false), r2(deadlines.Publication, "2027-02-03", 3, "8.26"))
	assertDate(t, "fatal", got.FatalDate, "2027-02-11")
	message := warningOf(t, got, "end_postponed_partial_hours").Message
	assertTrue(t, "adiado", strings.Contains(message, "Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC)"))
	assertTrue(t, "original date", strings.Contains(message, "Em autos eletrônicos, recomenda-se protocolar até a data original (10/02/2027)"))

	// An end day moved by a holiday (not reduced hours) has no such warning: published Mon 22/03/2027, 3 days: Tue 23
	// (1), Wed 24 (2); 25 and 26 skipped; Mon 29/03 (3).
	holiday := calcOn(t, tjsp(false), r2(deadlines.Publication, "2027-03-22", 3, "8.26"))
	assertDate(t, "holiday fatal", holiday.FatalDate, "2027-03-29")
	assertTrue(t, "no partial-hours warning", !holiday.HasWarning("end_postponed_partial_hours"))
}

// F4: counting backwards from a hearing (Arts. 219, 220 and 224 CPC; #81 round 2).
//
// Hearing Thu 18/03/2027, 10 business days (Art. 334 §5º), TJSP. The hearing day is
// excluded: Wed 17 (1), Tue 16 (2), Mon 15 (3), Fri 12 (4), Thu 11 (5), Wed 10 (6),
// Tue 09 (7), Mon 08 (8), Fri 05 (9), Thu 04/03/2027 (10). Same as Gemini's example.
func TestBackwardGeminiExampleOne(t *testing.T) {
	t.Parallel()
	got := calcOn(t, tjsp(false), backwardReq("2027-03-18", 10, "8.26"))
	assertDate(t, "fatal", got.FatalDate, "2027-03-04")
	assertDate(t, "start", got.StartDate, "2027-03-18")
	assertTrue(t, "backward warning", got.HasWarning("backward_deadline"))
	if got.RuleVersion != deadlines.RuleVersion {
		t.Errorf("rule version %s", got.RuleVersion)
	}

	// Internal target 2 business days before: Wed 03, Tue 02/03/2027.
	soft := calcOn(t, tjsp(false), withOffset(backwardReq("2027-03-18", 10, "8.26"), 2))
	assertDate(t, "soft", soft.SoftDate, "2027-03-02")
	assertTrue(t, "not clamped", !soft.HasWarning("soft_deadline_clamped"))
}

// Hearing Thu 28/01/2027, City of São Paulo, 10 business days: Wed 27 (1), Tue 26
// (2); Mon 25/01 (São Paulo's anniversary) skipped; Fri 22 (3), Thu 21 (4); 20/01
// back to 20/12 skipped (Art. 220 recess; also the TJSP court recess); Sat 19 and
// Sun 20 not business days; Fri 18/12 (5), Thu 17 (6), Wed 16 (7), Tue 15 (8), Mon 14
// (9), Fri 11/12/2026 (10). Same as Gemini's example.
func TestBackwardGeminiExampleTwoAcrossTheRecess(t *testing.T) {
	t.Parallel()
	got := calcOn(t, tjsp(true), backwardReq("2027-01-28", 10, "8.26/1"))
	assertDate(t, "fatal", got.FatalDate, "2026-12-11")
	recess := stepsOf(got, deadlines.StepSuspended)
	assertTrue(t, "Art. 220 step", len(recess) > 0 && *recess[0].LegalBasis == "Art. 220 CPC")

	// Outside the capital (no 25/01 holiday): 27 (1), 26 (2), 25 (3), 22 (4), 21 (5), 18/12 (6), 17 (7), 16 (8), 15 (9),
	// Mon 14/12/2026 (10). A missing holiday makes a backward date LATER.
	assertDate(t, "statewide", calcOn(t, tjsp(false), backwardReq("2027-01-28", 10, "8.26")).FatalDate, "2026-12-14")
}

// Hearing Mon 15/02/2027, 3 business days (Art. 455 §1º), TJSP: Fri 12 (1), Thu 11
// (2), Wed 10/02 (3) — reduced hours. Never later: back to the previous full
// business day; Tue 09 and Mon 08 (Carnaval) have no business → Fri 05/02/2027.
func TestBackwardNeverLandsOnAReducedHoursDay(t *testing.T) {
	t.Parallel()
	got := calcOn(t, tjsp(false), backwardReq("2027-02-15", 3, "8.26"))
	assertDate(t, "fatal", got.FatalDate, "2027-02-05")
	message := warningOf(t, got, "backward_boundary_moved_earlier").Message
	assertTrue(t, "both days", strings.Contains(message, "10/02/2027") && strings.Contains(message, "05/02/2027"))
}

// Hearing Thu 18/03/2027, 20 business days (Art. 477 caput), national calendar:
// March 17–15 (3), 12–08 (8), 05–01 (13), Feb 26–22 (18), Fri 19 (19), Thu 18/02/2027 (20).
func TestBackwardWithoutACourtCalendarWarnsThatTheDateMayBeLater(t *testing.T) {
	t.Parallel()
	got := calc(t, backwardReq("2027-03-18", 20, "8.26"), deadlines.National{})
	assertDate(t, "fatal", got.FatalDate, "2027-02-18")
	assertTrue(t, "later warning", strings.Contains(warningOf(t, got, "court_calendar_missing").Message, "MAIS TARDE"))
}

func TestBackwardRejectsDoublingAndSubstantiveKinds(t *testing.T) {
	t.Parallel()
	withDoubling := doubled(backwardReq("2027-03-18", 10, "8.26"), deadlines.PublicTreasury)
	substantiveKind := backwardReq("2027-03-18", 10, "8.26")
	substantiveKind.Kind, substantiveKind.Unit = deadlines.Substantive, deadlines.Days
	for _, req := range []deadlines.Request{withDoubling, substantiveKind} {
		if _, err := deadlines.Calculate(req, deadlines.National{}); err != deadlines.ErrInvalidBackwardDeadline {
			t.Errorf("error = %v", err)
		}
	}
}

func TestBackwardCalendarWindowReachesBeforeTheEvent(t *testing.T) {
	t.Parallel()
	if backwardReq("2027-01-28", 10, "8.26").CalendarFrom().After(dt("2026-12-11")) {
		t.Error("window must reach 11/12/2026")
	}
	assertDate(t, "forward window", r2(deadlines.Publication, "2027-01-28", 10, "8.26").CalendarFrom(), "2027-01-28")
}

// F3: the same act via DJEN and a portal (Tema 1.180 STJ × Res. CNJ 455/2022): the
// earlier date wins.
//
// TJSP, 15 business days. DJEN: available Mon 08/03/2027 → publication Tue 09/03 →
// 10 (1), 11 (2), 12 (3), 15 (4), 16 (5), 17 (6), 18 (7), 19 (8), 22 (9), 23 (10), 24
// (11); 25 and 26/03 skipped; 29 (12), 30 (13), 31 (14), Thu 01/04/2027 (15). Portal:
// sent Mon 08/03, not consulted → tacit Thu 18/03 (+10 calendar days) → 19 (1), 22
// (2), 23 (3), 24 (4); 25 and 26 skipped; 29 (5), 30 (6), 31 (7), 01/04 (8), 02 (9),
// 05 (10), 06 (11), 07 (12), 08 (13), 09 (14), Mon 12/04/2027 (15). Gemini's example
// gives 31/03 and 09/04: it does not skip the TJSP's Quinta-feira Santa (25/03).
func TestDuplicateChannelsGeminiExample(t *testing.T) {
	t.Parallel()
	req := r2(deadlines.Availability, "2027-03-08", 15, "8.26")
	req.Alternate = &deadlines.AlternateTrigger{Kind: deadlines.TacitElectronic, Date: dt("2027-03-08")}
	got := calcOn(t, tjsp(false), req)
	assertDate(t, "fatal", got.FatalDate, "2027-04-01")
	ch := got.Channels
	if ch == nil || ch.Adopted != deadlines.ChannelPrimary {
		t.Fatalf("channels = %+v", ch)
	}
	assertDate(t, "primary", ch.PrimaryFatalDate, "2027-04-01")
	assertDate(t, "alternate", ch.AlternateFatalDate, "2027-04-12")
	want := "Duplicidade de canais (Tema 1.180 STJ × Res. CNJ 455/2022): data mais cedo adotada (01/04/2027). Data pelo " +
		"outro canal: 12/04/2027. Conferir certidão nos autos."
	if message := warningOf(t, got, "duplicate_channels").Message; message != want {
		t.Errorf("message = %q", message)
	}
	assertDate(t, "publication", *got.PublicationDate, "2027-03-09")
}

// National calendar, 5 business days. Portal: consulted Wed 10/03/2027 → Thu 11 (1),
// Fri 12 (2), Mon 15 (3), Tue 16 (4), Wed 17/03/2027 (5). DJEN: available Fri 12/03
// → publication Mon 15/03 → 16 (1), 17 (2), 18 (3), 19 (4), Mon 22/03/2027 (5).
func TestDuplicateChannelsAdoptThePortalWhenItIsEarlier(t *testing.T) {
	t.Parallel()
	req := r2(deadlines.Availability, "2027-03-12", 5, "8.26")
	req.Alternate = &deadlines.AlternateTrigger{Kind: deadlines.Intimation, Date: dt("2027-03-10")}
	got := calc(t, req, deadlines.National{})
	assertDate(t, "fatal", got.FatalDate, "2027-03-17")
	if got.Channels.Adopted != deadlines.ChannelAlternate {
		t.Errorf("adopted %s", got.Channels.Adopted)
	}
	assertTrue(t, "other channel", strings.Contains(warningOf(t, got, "duplicate_channels").Message, "Data pelo outro canal: 22/03/2027"))
}

func TestDuplicateChannelsNeedAGazettePrimaryAndAPortalAlternate(t *testing.T) {
	t.Parallel()
	portal := &deadlines.AlternateTrigger{Kind: deadlines.Intimation, Date: dt("2027-03-10")}
	portalPrimary := r2(deadlines.Intimation, "2027-03-12", 5, "8.26")
	portalPrimary.Alternate = portal
	gazetteAlternate := r2(deadlines.Availability, "2027-03-12", 5, "8.26")
	gazetteAlternate.Alternate = &deadlines.AlternateTrigger{Kind: deadlines.Publication, Date: dt("2027-03-10")}
	substantiveKind := r2(deadlines.Availability, "2027-03-12", 5, "8.26")
	substantiveKind.Kind, substantiveKind.Unit, substantiveKind.Alternate = deadlines.Substantive, deadlines.Days, portal
	for _, req := range []deadlines.Request{portalPrimary, gazetteAlternate, substantiveKind} {
		if _, err := deadlines.Calculate(req, deadlines.National{}); err != deadlines.ErrInvalidAlternateTrigger {
			t.Errorf("error = %v", err)
		}
	}
}

// #104: STF and STJ (RISTF arts. 78 and 105; RISTJ arts. 81 and 106; Res. STF
// 700/2020 art. 3º). The STF days the seeds record around the examples: recess
// 20/12–06/01 (RISTF art. 78 §1º), January férias 07–31/01 and July férias 02–31/07
// (RISTF arts. 78 and 105; Portaria STF 124/2026 for July 2026).
func stf() *deadlines.CourtCalendar {
	return deadlines.NewCourtCalendar([]deadlines.LocalEntry{
		entry("stf-2026-recesso", deadlines.EntryRecess, "2026-12-20", "2026-12-31", "Recesso"),
		entry("stf-2027-recesso", deadlines.EntryRecess, "2027-01-01", "2027-01-06", "Recesso"),
		entry("stf-2027-ferias-jan", deadlines.EntryDeadlineSuspension, "2027-01-07", "2027-01-31", "Férias coletivas"),
		entry("stf-2027-ferias-jul", deadlines.EntryDeadlineSuspension, "2027-07-02", "2027-07-31", "Férias coletivas"),
	}, nil)
}

// "DJ do dia" Tue 09/03/2027 = publication date (H3) → Wed 10 (1), Thu 11 (2), Fri
// 12 (3), Mon 15 (4), Tue 16/03/2027 (5). Same as Gemini's example.
func TestSTFDJDoDiaIsThePublicationDate(t *testing.T) {
	t.Parallel()
	got := calcOn(t, stf(), r2(deadlines.Publication, "2027-03-09", 5, "1.00"))
	assertDate(t, "fatal", got.FatalDate, "2027-03-16")
	want := "No STF, 'DJ do dia' é tratado como data de publicação (Res. STF 700/2020, art. 3º); confirme a data de " +
		"publicação na certidão do DJe."
	if message := warningOf(t, got, "stf_dj_do_dia").Message; message != want {
		t.Errorf("message = %q", message)
	}
	assertTrue(t, "no vacation", !got.HasWarning("stf_collective_vacation"))
}

// Gemini's H2: DJe divulgado Mon 08/03/2027 at 19h → publication Tue 09/03/2027
// (Res. STF 700/2020 art. 3º), 15 business days. Easter 2027 is Sun 28/03, so Lei
// 5.010/1966 Art. 62 II covers Wed 24 to Sun 28/03; applied at the STF since rule
// 2026-12-04.7 (H4). Counting: 10, 11, 12 (3); 15–19 (8); 22 (9), 23 (10); 24, 25, 26
// skipped; 29 (11), 30 (12), 31 (13), 01/04 (14), Fri 02/04/2027 (15).
func TestSTFGeminiH2ExampleSkipsHolyWeekUnderArt62(t *testing.T) {
	t.Parallel()
	got := calc(t, r2(deadlines.Publication, "2027-03-09", 15, "1.00"), deadlines.National{})
	assertDate(t, "fatal", got.FatalDate, "2027-04-02")
	assertTrue(t, "no movable warning", !got.HasWarning("movable_court_holidays_not_applied"))
	assertTrue(t, "Art. 62 II", strings.Contains(*stepOn(t, got, "2027-03-25").LegalBasis, "Art. 62, II"))
}

// Published Tue 29/06/2027 at the STF, 5 days: Wed 30/06 (1), Thu 01/07 (2);
// 02/07–31/07 suspended (férias, RISTF art. 105); Sun 01/08; Mon 02/08 (3), Tue 03
// (4), Wed 04/08/2027 (5).
func TestSTFJulyVacationSuspendsUntilTheSecondOfAugust(t *testing.T) {
	t.Parallel()
	got := calcOn(t, stf(), r2(deadlines.Publication, "2027-06-29", 5, "1.00"))
	assertDate(t, "fatal", got.FatalDate, "2027-08-04")
	assertDate(t, "resumed", stepsOf(got, deadlines.StepCounted)[2].Date, "2027-08-02")
	want := "Férias coletivas no STF (RISTF art. 105): prazos cíveis suspensos, mas prazos penais e urgentes correm " +
		"normalmente — confira o calendário oficial do STF."
	if message := warningOf(t, got, "stf_collective_vacation").Message; message != want {
		t.Errorf("message = %q", message)
	}
}

// Published Fri 18/12/2026 at the STF, 5 days: 20/12–06/01 recess, 07/01–31/01
// férias (and 20/12–20/01 Art. 220); Mon 01/02 (1), 02 (2), 03 (3), 04 (4), Fri 05/02/2027 (5).
func TestSTFJanuaryVacationResumesInFebruary(t *testing.T) {
	t.Parallel()
	got := calcOn(t, stf(), r2(deadlines.Publication, "2026-12-18", 5, "1.00"))
	assertDate(t, "fatal", got.FatalDate, "2027-02-05")
	assertTrue(t, "vacation warning", got.HasWarning("stf_collective_vacation"))
}

func TestSTFPortalTriggerWarnsAboutPersonalIntimation(t *testing.T) {
	t.Parallel()
	got := calc(t, r2(deadlines.Intimation, "2027-03-09", 5, "1.00"), deadlines.National{})
	assertTrue(t, "Res. STF 700", strings.Contains(warningOf(t, got, "stf_personal_intimation").Message, "Res. STF 700/2020"))
	other := calc(t, r2(deadlines.Intimation, "2027-03-09", 5, "8.26"), deadlines.National{})
	assertTrue(t, "TJSP is silent", !other.HasWarning("stf_personal_intimation") && !other.HasWarning("stf_dj_do_dia"))
}

// Published Tue 30/06/2026 at the STJ, 5 days, with the July 2026 férias (Portaria
// STJ/GP 455/2026) recorded: Wed 01/07 (1); 02/07–31/07 suspended; Sat 01 and Sun
// 02/08; Mon 03/08 (2), 04 (3), 05 (4), Thu 06/08/2026 (5).
func TestSTJJulyVacationHasItsOwnWarning(t *testing.T) {
	t.Parallel()
	cal := deadlines.NewCourtCalendar([]deadlines.LocalEntry{
		entry("stj-2026-ferias-jul", deadlines.EntryDeadlineSuspension, "2026-07-02", "2026-07-31", "Férias forenses"),
	}, nil)
	got := calcOn(t, cal, r2(deadlines.Publication, "2026-06-30", 5, "3.00"))
	assertDate(t, "fatal", got.FatalDate, "2026-08-06")
	assertTrue(t, "STJ warning", strings.Contains(warningOf(t, got, "stj_collective_vacation").Message, "RISTJ arts. 81 e 106"))
	assertTrue(t, "no STF warning", !got.HasWarning("stf_collective_vacation"))
}

func TestVacationWindows(t *testing.T) {
	t.Parallel()
	rows := []struct {
		from, to string
		want     bool
	}{
		{"2027-01-15", "2027-01-21", true},
		{"2027-01-15", "2027-01-20", false},
		{"2027-07-31", "2027-08-04", true},
		{"2027-02-01", "2027-07-01", false},
		{"2026-11-01", "2028-03-01", true},
	}
	for _, r := range rows {
		if got := deadlines.TouchesVacation(dt(r.from), dt(r.to)); got != r.want {
			t.Errorf("TouchesVacation(%s, %s) = %v", r.from, r.to, got)
		}
	}
}
