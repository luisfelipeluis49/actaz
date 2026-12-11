package deadlines

import (
	"fmt"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"go.laravel.com/date"
)

// boundary says which end of a period an Art. 224 §1º postponement concerns.
type boundary int

const (
	boundaryStart boundary = iota
	boundaryEnd
)

func (b boundary) label() string {
	if b == boundaryStart {
		return "dia do começo"
	}

	return "dia do vencimento"
}

// walk is a day-by-day walk over a calendar that writes the trail.
type walk struct {
	cal   Calendar
	court courtref.Ref
	trail []Step
}

func (w *walk) reason(d date.Date) (Reason, bool) { return w.cal.Reason(w.court, d) }

func (w *walk) excluded(d date.Date) bool { return IsExcluded(w.cal, w.court, d) }

func (w *walk) hasKind(d date.Date, kind NonWorkingKind) bool {
	reason, ok := w.reason(d)

	return ok && reason.Kind == kind
}

func (w *walk) step(d date.Date, kind StepKind, description, basis string) {
	step := Step{Date: d, Kind: kind, Description: description}
	if basis != "" {
		step.LegalBasis = &basis
	}
	w.trail = append(w.trail, step)
}

// procedure is one procedural deadline in business days (Arts. 219, 220, 224 and
// 231 CPC; Lei 11.419/2006, Arts. 4º and 5º).
type procedure struct {
	*walk
	req        Request
	calc       *Calculation
	intimation date.Date
	start      date.Date
	last       date.Date
	fatal      date.Date
	length     int
}

func calculateProcedural(req Request, cal Calendar) (Calculation, error) {
	if req.Unit != BusinessDays {
		return Calculation{}, ErrProceduralRequiresBusinessDays
	}
	calc := newCalculation(req)
	p := &procedure{walk: &walk{cal: cal, court: req.Court}, req: req, calc: &calc}
	if err := p.compute(); err != nil {
		return Calculation{}, err
	}
	calc.Trail = p.trail

	return calc, nil
}

func (p *procedure) compute() error {
	steps := []func() error{p.findStart, p.applyDoubling, p.countDays, p.findFatal, p.warnPartialHoursEnd, p.warnStartOutage}
	for _, run := range steps {
		if err := run(); err != nil {
			return err
		}
	}
	p.step(p.fatal, StepFatal, "prazo fatal (vencimento)", "Art. 224, caput, CPC")

	return p.soft()
}

// findStart sets the excluded start day. TODO(legal): Art. 231 V makes "o dia
// útil seguinte à consulta" the dia do começo, which Art. 224 then excludes; the
// notification date itself is treated as the excluded start day (the earlier,
// conservative reading).
func (p *procedure) findStart() error {
	var err error
	if p.intimation, err = p.intimationDate(); err != nil {
		return err
	}
	p.start = p.intimation
	// #103, I5: for a confirmed electronic citation the 5th business day after
	// the confirmation is the first counted day, whatever the 4th day's hours;
	// the 4th day is only the arithmetic step before it and is never protracted
	// under Art. 224 §1º.
	if p.req.TriggerKind != ElectronicCitationConfirmed {
		if p.start, err = p.postponeBoundary(p.intimation, boundaryStart); err != nil {
			return err
		}
	}
	p.step(p.start, StepStartDay, "dia do começo do prazo — excluído da contagem", "Art. 224, caput, CPC")

	return nil
}

func (p *procedure) countDays() error {
	var err error
	p.last, err = p.countBusinessDays(p.start, p.length)

	return err
}

func (p *procedure) findFatal() error {
	var err error
	p.fatal, err = p.postponeBoundary(p.last, boundaryEnd)

	return err
}

// warnPartialHoursEnd: #103, I8: reduced hours on the end day protract it (Art.
// 224 §1º), but in electronic records the court's system may already accept
// filings that day, so the original date is recommended.
func (p *procedure) warnPartialHoursEnd() error {
	if p.fatal == p.last || !p.hasKind(p.last, PartialHours) {
		return nil
	}
	p.calc.warn("end_postponed_partial_hours", fmt.Sprintf(
		"Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC). Em autos eletrônicos, recomenda-se "+
			"protocolar até a data original (%s) por segurança.", formatDateBR(p.last)))

	return nil
}

// warnStartOutage: #98, item 7: Art. 224 §1º protracts a start day with
// "indisponibilidade da comunicação eletrônica". The postponement stays, and the
// fatal date without it is shown as the earlier, cautious alternative.
func (p *procedure) warnStartOutage() error {
	if p.start == p.intimation || !p.hasKind(p.intimation, SystemUnavailable) {
		return nil
	}
	alt := &walk{cal: p.cal, court: p.court}
	last, err := alt.countBusinessDays(p.intimation, p.length)
	if err != nil {
		return err
	}
	fatal, err := alt.postponeBoundary(last, boundaryEnd)
	if err != nil {
		return err
	}
	if fatal.Before(p.fatal) {
		p.calc.warn("start_postponed_by_outage", startOutageMessage(p, fatal))
	}

	return nil
}

func startOutageMessage(p *procedure, alternative date.Date) string {
	return fmt.Sprintf(
		"O dia do começo (%s) teve indisponibilidade do sistema e foi protraído para %s (Art. 224, §1º, CPC), o que "+
			"leva o vencimento a %s. Sem essa protração, o vencimento seria %s: por cautela, considere %s.",
		formatDateBR(p.intimation), formatDateBR(p.start), formatDateBR(p.fatal),
		formatDateBR(alternative), formatDateBR(alternative))
}

func (p *procedure) soft() error {
	soft, clamped, err := SoftTarget(p.fatal, p.req.SoftOffsetDays, p.start, p.court, p.cal)
	if err != nil {
		return err
	}
	p.step(soft, StepSoftTarget,
		fmt.Sprintf("prazo interno — %d dia(s) útil(eis) antes do vencimento", p.req.SoftOffsetDays), "")
	if clamped {
		p.calc.warn("soft_deadline_clamped", "O prazo interno foi ajustado para não ficar antes do início do prazo.")
	}
	p.calc.FatalDate, p.calc.SoftDate, p.calc.StartDate = p.fatal, soft, p.start
	p.calc.EffectiveLength = p.length

	return nil
}

// applyDoubling doubles the length when the user chose a reason and records the
// conditions the engine cannot know (docs/domain/deadlines.md §2a, item 4).
func (p *procedure) applyDoubling() error {
	p.length = p.req.Length
	reason := p.req.DoubledReason
	if reason == "" {
		return nil
	}
	p.length = p.req.Length * 2
	p.step(p.req.TriggerDate, StepDoubled,
		fmt.Sprintf("prazo em dobro (%s) — %d dias úteis passam a %d", reason.Label(), p.req.Length, p.length),
		reason.LegalBasis())
	p.calc.warn("doubled_deadline_conditions", doublingConditions[reason])
	p.calc.warn("doubling_does_not_stack",
		"As hipóteses de prazo em dobro (Arts. 180, 183, 186 e 229 CPC) não se acumulam: mesmo que mais de uma se "+
			"aplique, o prazo é dobrado uma única vez. Prazos materiais (decadência, prescrição) nunca são dobrados.")

	return nil
}

// postponeBoundary is Art. 224 §1º CPC: a start or end day with partial hours or
// unavailable systems moves to the next business day. The start day may land in
// the Art. 220 recess or a court suspension (courts work then); the end day must
// be countable.
func (w *walk) postponeBoundary(d date.Date, b boundary) (date.Date, error) {
	reason, ok := w.reason(d)
	if !ok || !reason.Kind.PostponesBoundary() {
		return d, nil
	}
	candidate := d
	for range maxWalkDays {
		var err error
		if candidate, err = nextDay(candidate); err != nil {
			return d, err
		}
		if w.acceptable(candidate, b) {
			w.postponed(candidate, b, reason, d)

			return candidate, nil
		}
	}

	return d, ErrDateOutOfRange
}

func (w *walk) postponed(to date.Date, b boundary, reason Reason, from date.Date) {
	w.step(to, StepPostponed, fmt.Sprintf("%s protraído: %s em %s — primeiro dia útil seguinte",
		b.label(), reason.Description, formatDateBR(from)), "Art. 224 §1º CPC")
}

func (w *walk) acceptable(d date.Date, b boundary) bool {
	reason, ok := w.reason(d)
	switch {
	case b == boundaryStart && !ok:
		return true
	case b == boundaryStart:
		return !reason.Kind.ExcludesDay() && !reason.Kind.PostponesBoundary()
	case !ok:
		return !InRecess(d)
	default:
		return false
	}
}

// counter walks forward counting business days (Art. 219 CPC) and skipping the
// Art. 220 CPC recess (20/12–20/01).
type counter struct {
	w        *walk
	length   int
	counted  int
	inRecess bool
}

// countBusinessDays returns the last counted day.
func (w *walk) countBusinessDays(start date.Date, length int) (date.Date, error) {
	c := &counter{w: w, length: length}
	d := start
	for range maxWalkDays {
		var err error
		if d, err = nextDay(d); err != nil {
			return d, err
		}
		if c.visit(d) {
			return d, nil
		}
	}

	return d, ErrDateOutOfRange
}

// visit handles one day and reports whether it was the last counted day.
func (c *counter) visit(d date.Date) bool {
	if InRecess(d) {
		c.recess(d)

		return false
	}
	c.inRecess = false
	reason, ok := c.w.reason(d)
	if ok && reason.Kind.StopsCounting() {
		c.w.step(d, StepSkipped, reason.Description+" — não contado", reason.LegalBasis)

		return false
	}
	c.counted++
	c.w.step(d, StepCounted, fmt.Sprintf("%dº dia útil%s", c.counted, countedNote(reason, ok)), "Art. 219 CPC")

	return c.counted == c.length
}

func countedNote(reason Reason, ok bool) string {
	if !ok {
		return ""
	}

	return fmt.Sprintf(" (%s; conta no curso do prazo)", reason.Description)
}

func (c *counter) recess(d date.Date) {
	if !c.inRecess {
		c.w.step(d, StepSuspended,
			"recesso forense — curso do prazo suspenso de 20/12 a 20/01, dias não contados", "Art. 220 CPC")
	}
	c.inRecess = true
}

// nextBusinessDayAfter is the next day the calendar does not exclude, writing
// each skipped day to the trail.
func (w *walk) nextBusinessDayAfter(d date.Date) (date.Date, error) {
	candidate := d
	for range maxWalkDays {
		var err error
		if candidate, err = nextDay(candidate); err != nil {
			return d, err
		}
		reason, ok := w.reason(candidate)
		if !ok || !reason.Kind.ExcludesDay() {
			return candidate, nil
		}
		w.step(candidate, StepSkipped, reason.Description+" — não é dia útil", reason.LegalBasis)
	}

	return d, ErrDateOutOfRange
}

// peekNextBusinessDay is the next business day, without writing to the trail.
func (w *walk) peekNextBusinessDay(d date.Date) (date.Date, error) {
	candidate := d
	for range maxWalkDays {
		var err error
		if candidate, err = nextDay(candidate); err != nil {
			return d, err
		}
		if !w.excluded(candidate) {
			return candidate, nil
		}
	}

	return d, ErrDateOutOfRange
}
