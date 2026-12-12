package deadlines

import (
	"fmt"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/date"
)

const (
	movableHolidaysMessage = "Carnaval, Semana Santa, 11/08, 01/11 e 08/12 só são aplicados à Justiça Federal e aos " +
		"Tribunais Superiores (STF, STJ, TST, TSE e STM; Lei 5.010/1966, Art. 62). Para os demais tribunais, " +
		"dependem do calendário local do tribunal."
	backwardCalendarMissing = "Calendário específico do tribunal não configurado: na contagem para trás, feriados " +
		"locais e suspensões não cadastrados deixam a data-limite calculada MAIS TARDE que a real. Confira o " +
		"calendário do tribunal e, na dúvida, cumpra antes."
)

func calendarWarnings(req Request, cal Calendar, calc *Calculation) {
	hasLocal := cal.HasLocalCalendar(req.Court)
	switch {
	case !hasLocal && req.TriggerKind == BackwardFromEvent:
		// Counting backwards, a missing holiday makes the date LATER than the
		// real one: the opposite of the forward case (#103, F4).
		calc.warn("court_calendar_missing", backwardCalendarMissing)
	case !hasLocal:
		calc.warn("court_calendar_missing", forwardCalendarMissing(req))
	}
	if !req.Court.ObservesFederalJusticeHolidays() && !hasLocal {
		calc.warn("movable_court_holidays_not_applied", movableHolidaysMessage)
	}
	if calc.StartDate.Year < 2003 || calc.FatalDate.Year < 2003 {
		calc.warn("calendar_before_2003", "O calendário nacional foi validado apenas a partir de 2003 (Lei 10.607/2002).")
	}
}

func forwardCalendarMissing(req Request) string {
	scope := "feriados nacionais"
	if req.Court.ObservesFederalJusticeHolidays() {
		scope = "feriados nacionais, os feriados da Justiça Federal e dos Tribunais Superiores (Lei 5.010/1966, Art. 62)"
	}
	recess := ""
	if req.Kind == Procedural {
		recess = " e o recesso do Art. 220 CPC"
	}

	return "Calendário específico do tribunal não configurado: o cálculo considera " + scope + recess +
		" e apenas as entradas locais já cadastradas. Feriados locais e suspensões não considerados fazem a data " +
		"calculada ficar mais cedo que a real (direção conservadora); confira o calendário do tribunal."
}

func (c *CourtCalendar) coverageWarnings(req Request, calc *Calculation) {
	// Backward deadlines end before their trigger, and a portal trigger may
	// precede the DJEN one, so the window is the min and max of every date used.
	from, to := calculationWindow(req, *calc)
	if req.Alternate != nil {
		from, to = earlier(from, req.Alternate.Date), later(to, req.Alternate.Date)
	}
	c.missingYearsWarning(req, calc, from.Year, to.Year)
	c.outageWarnings(calc)
	c.recordsSpecificWarning(calc, from, to)
}

func (c *CourtCalendar) missingYearsWarning(req Request, calc *Calculation, fromYear, toYear int) {
	if len(c.coveredYears) == 0 {
		return
	}
	missing := c.missingYears(fromYear, toYear)
	if len(missing) == 0 {
		return
	}
	effect := "o que deixa a data calculada mais cedo que a real (direção conservadora)"
	if req.TriggerKind == BackwardFromEvent {
		effect = "o que, na contagem para trás, deixa a data-limite calculada MAIS TARDE que a real: na dúvida, cumpra antes"
	}
	calc.warn("court_calendar_year_missing", fmt.Sprintf(
		"O calendário do tribunal não está completo para %s: feriados e suspensões locais desse período podem faltar, %s.",
		strings.Join(missing, ", "), effect))
}

func (c *CourtCalendar) missingYears(fromYear, toYear int) []string {
	var missing []string
	for year := fromYear; year <= toYear; year++ {
		if !c.coveredYears[year] {
			missing = append(missing, strconv.Itoa(year))
		}
	}

	return missing
}

func (c *CourtCalendar) recordsSpecificWarning(calc *Calculation, from, to date.Date) {
	var skipped []string
	for _, e := range c.recordsSpecific {
		if e.intersects(from, to) {
			skipped = append(skipped, fmt.Sprintf("%s (%s a %s)", e.Title, formatDateBR(e.StartsOn), formatDateBR(e.EndsOn)))
		}
	}
	if len(skipped) == 0 {
		return
	}
	calc.warn("court_calendar_records_specific", fmt.Sprintf(
		"Entradas do calendário restritas a autos eletrônicos ou físicos não foram aplicadas, porque o processo não "+
			"indica o meio de tramitação: %s. Confira se alguma se aplica a este processo.",
		strings.Join(skipped, "; ")))
}

func (c *CourtCalendar) outages() []LocalEntry {
	var outages []LocalEntry
	for _, e := range c.entries {
		if e.Type == EntrySystemUnavailability {
			outages = append(outages, e)
		}
	}

	return outages
}

// outageWarnings says when an outage on a start or end day did not qualify, and
// when an end day was extended only under the "or" reading (Res. CNJ 185/2013
// Art. 11) that Res. CNJ 455/2022 Art. 8º's "e" would not allow (#98, item 6).
func (c *CourtCalendar) outageWarnings(calc *Calculation) {
	outages := c.outages()
	c.ignoredOutageWarning(calc, outages)
	c.outageReadingWarning(calc, outages)
}

func (c *CourtCalendar) ignoredOutageWarning(calc *Calculation, outages []LocalEntry) {
	var ignored []string
	for _, e := range outages {
		if !e.TakesEffect() && (e.covers(calc.StartDate) || e.covers(calc.FatalDate)) {
			ignored = append(ignored, fmt.Sprintf("%s (%s: %s)", e.Title, formatDateBR(e.StartsOn), e.Outage.Describe()))
		}
	}
	if len(ignored) == 0 {
		return
	}
	calc.warn("outage_not_qualifying", fmt.Sprintf(
		"Indisponibilidade que não prorroga o prazo: %s. Só prorroga se um ato do tribunal conceder a prorrogação, "+
			"se passar de 60 minutos entre 6h e 23h ou se houver indisponibilidade entre 23h e 24h "+
			"(Res. CNJ 185/2013, Art. 11; Res. CNJ 455/2022, Art. 8º).",
		strings.Join(ignored, "; ")))
}

func (c *CourtCalendar) outageReadingWarning(calc *Calculation, outages []LocalEntry) {
	end, ok := lastCountedDate(calc.Trail)
	if !ok || end == calc.FatalDate {
		return
	}
	for _, e := range outages {
		if e.outageOrOnly() && e.covers(end) {
			calc.warn("outage_extension_reading", outageReadingMessage(formatDateBR(end)))

			return
		}
	}
}

func outageReadingMessage(day string) string {
	return "O vencimento foi prorrogado por indisponibilidade do sistema em " + day + " que se enquadra em apenas " +
		"uma das hipóteses (mais de 60 minutos entre 6h e 23h, ou entre 23h e 24h), sem ato do tribunal. A Res. " +
		"CNJ 185/2013, Art. 11, e a Lei 11.419/2006, Art. 10, §2º, admitem a prorrogação (\"ou\"); o texto " +
		"original da Res. CNJ 455/2022, Art. 8º, usa \"e\". Por cautela, considere " + day + "."
}

func lastCountedDate(trail []Step) (date.Date, bool) {
	for i := len(trail) - 1; i >= 0; i-- {
		if trail[i].Kind == StepCounted {
			return trail[i].Date, true
		}
	}

	return date.Date{}, false
}

// STF and STJ notices (#104; #81 round 2, H2–H4). The suspension days
// themselves are court-calendar entries seeded from each court's acts; these
// are the warnings that go with them.
const (
	segmentSTF = STFSegment
	segmentSTJ = 3

	// stfVacation is H4, the text decided in #81 round 2, verbatim.
	stfVacation = "Férias coletivas no STF (RISTF art. 105): prazos cíveis suspensos, mas prazos penais e urgentes " +
		"correm normalmente — confira o calendário oficial do STF."
	// stjVacation is the same treatment for the STJ (#104): RISTJ arts. 81 e 106;
	// LC 35/1979, Art. 66 §1º.
	stjVacation = "Férias forenses no STJ (RISTJ arts. 81 e 106): prazos cíveis suspensos, mas prazos penais e " +
		"urgentes podem correr normalmente — confira o calendário oficial do STJ."
	// stfDJDoDia is H3.
	stfDJDoDia = "No STF, 'DJ do dia' é tratado como data de publicação (Res. STF 700/2020, art. 3º); confirme a " +
		"data de publicação na certidão do DJe."
	// stfPersonalIntimation is H2: Res. STF 700/2020, art. 3º §1º and §2º, II–III.
	stfPersonalIntimation = "No STF, o prazo do advogado particular corre da publicação no DJe (Res. STF 700/2020, " +
		"art. 3º, §1º). Intimação eletrônica e ciência tácita (Lei 11.419/2006, art. 5º) valem só para a parte com " +
		"prerrogativa de intimação pessoal (art. 3º, §2º, III): confirme que é o caso."
)

func superiorCourtWarnings(req Request, calc *Calculation) {
	segment := int(req.Court.Segment)
	if segment == segmentSTF {
		stfTriggerWarnings(req, calc)
	}
	if req.Kind != Procedural {
		return
	}
	from, to := earlier(calc.StartDate, calc.FatalDate), later(calc.StartDate, calc.FatalDate)
	if !TouchesVacation(from, to) {
		return
	}
	switch segment {
	case segmentSTF:
		calc.warn("stf_collective_vacation", stfVacation)
	case segmentSTJ:
		calc.warn("stj_collective_vacation", stjVacation)
	}
}

func stfTriggerWarnings(req Request, calc *Calculation) {
	if req.TriggerKind == Publication {
		calc.warn("stf_dj_do_dia", stfDJDoDia)
	}
	if req.TriggerKind.IsPortal() {
		calc.warn("stf_personal_intimation", stfPersonalIntimation)
	}
}

// TouchesVacation reports whether from..to meets 21/01–31/01 or 02/07–31/07 of
// any year (H4: the férias outside the recess).
func TouchesVacation(from, to date.Date) bool {
	periods := [][2]date.Date{}
	for year := from.Year; year <= to.Year; year++ {
		periods = append(periods,
			[2]date.Date{{Year: year, Month: time.January, Day: 21}, {Year: year, Month: time.January, Day: 31}},
			[2]date.Date{{Year: year, Month: time.July, Day: 2}, {Year: year, Month: time.July, Day: 31}})
	}
	for _, p := range periods {
		if !p[0].After(to) && !from.After(p[1]) {
			return true
		}
	}

	return false
}
