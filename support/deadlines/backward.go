package deadlines

import (
	"fmt"

	"go.laravel.com/date"
)

// Counting backwards from an event, usually a hearing (#103, F4; #81 round 2).
//
// Rule (F4): backward(event_date, N): (1) exclude the event day; (2) step back
// day by day, skipping weekends, holidays, days without court business, court
// suspensions of deadlines and the Art. 220 CPC recess, until N business days
// are reached; (3) the Nth business day reached is the last day to act. Skipping
// a day always moves the date earlier, so the act keeps at least the statutory
// lead time; the date is never moved later.

type backward struct {
	*walk
	req      Request
	calc     *Calculation
	event    date.Date
	date     date.Date
	counted  int
	inRecess bool
}

func calculateBackward(req Request, cal Calendar) (Calculation, error) {
	if req.Kind != Procedural || req.Unit != BusinessDays || req.DoubledReason != "" || req.Alternate != nil {
		return Calculation{}, ErrInvalidBackwardDeadline
	}
	calc := newCalculation(req)
	b := &backward{walk: &walk{cal: cal, court: req.Court}, req: req, calc: &calc, event: req.TriggerDate}
	if err := b.compute(); err != nil {
		return Calculation{}, err
	}
	calc.Trail = b.trail

	return calc, nil
}

func (b *backward) compute() error {
	b.step(b.event, StepTrigger, "data do evento (audiência) — excluída da contagem para trás", "Art. 224, caput, CPC")
	if err := b.countBack(); err != nil {
		return err
	}
	b.calc.StartDate = b.event
	if err := b.moveBoundaryEarlier(); err != nil {
		return err
	}
	b.step(b.date, StepFatal, fmt.Sprintf("data-limite — %d dia(s) útil(eis) antes de %s",
		b.req.Length, formatDateBR(b.event)), "Arts. 219 e 224 CPC (contagem para trás)")
	soft, err := b.softTarget()
	if err != nil {
		return err
	}
	b.warnBackward()
	b.calc.FatalDate, b.calc.SoftDate = b.date, soft

	return nil
}

func (b *backward) softTarget() (date.Date, error) {
	soft, _, err := SoftTarget(b.date, b.req.SoftOffsetDays, minDate, b.court, b.cal)
	b.step(soft, StepSoftTarget,
		fmt.Sprintf("prazo interno — %d dia(s) útil(eis) antes da data-limite", b.req.SoftOffsetDays), "")

	return soft, err
}

func (b *backward) countBack() error {
	b.date = b.event
	for range maxWalkDays {
		if b.counted >= b.req.Length {
			return nil
		}
		var err error
		if b.date, err = previousDay(b.date); err != nil {
			return err
		}
		b.visit(b.date)
	}
	if b.counted >= b.req.Length {
		return nil
	}

	return ErrDateOutOfRange
}

func (b *backward) visitRecess(d date.Date) {
	if !b.inRecess {
		b.step(d, StepSuspended,
			"recesso forense (20/12 a 20/01) — dias não contados na contagem para trás", "Art. 220 CPC")
	}
	b.inRecess = true
}

func (b *backward) visit(d date.Date) {
	if InRecess(d) {
		b.visitRecess(d)

		return
	}
	b.inRecess = false
	reason, ok := b.reason(d)
	if ok && reason.Kind.StopsCounting() {
		b.step(d, StepSkipped, reason.Description+" — não contado", reason.LegalBasis)

		return
	}
	b.counted++
	note := ""
	if ok {
		note = fmt.Sprintf(" (%s; conta)", reason.Description)
	}
	b.step(d, StepCounted, fmt.Sprintf("%dº dia útil antes do evento%s", b.counted, note), "Art. 219 CPC")
}

// moveBoundaryEarlier handles an Nth day back with reduced hours or an outage.
// TODO(legal): the rule does not say what happens then (Art. 224 §1º protracts
// only forward). Never later: the last day moves back to the previous full
// business day.
func (b *backward) moveBoundaryEarlier() error {
	nominal := b.date
	boundary, ok := b.reason(nominal)
	if !ok || !boundary.Kind.PostponesBoundary() {
		return nil
	}
	candidate, err := b.previousFullDay(nominal)
	if err != nil {
		return err
	}
	b.recordEarlier(boundary, nominal, candidate)
	b.date = candidate

	return nil
}

func (b *backward) recordEarlier(boundary Reason, nominal, candidate date.Date) {
	b.step(candidate, StepPostponed, fmt.Sprintf(
		"último dia antecipado: %s em %s — dia útil inteiro anterior (nunca se adia)",
		boundary.Description, formatDateBR(nominal)), "Art. 224 §1º CPC (por cautela)")
	b.calc.warn("backward_boundary_moved_earlier", fmt.Sprintf(
		"O %dº dia útil antes do evento (%s) tem %s. Por cautela, a data-limite foi antecipada para %s (na contagem "+
			"para trás a data nunca é adiada).",
		b.req.Length, formatDateBR(nominal), boundary.Description, formatDateBR(candidate)))
}

func (b *backward) previousFullDay(d date.Date) (date.Date, error) {
	for range maxWalkDays {
		var err error
		if d, err = previousDay(d); err != nil {
			return d, err
		}
		if !InRecess(d) && b.isFullBusinessDay(d) {
			break
		}
	}

	return d, nil
}

func (b *backward) isFullBusinessDay(d date.Date) bool {
	reason, ok := b.reason(d)

	return !ok || (!reason.Kind.StopsCounting() && !reason.Kind.PostponesBoundary())
}

func (b *backward) warnBackward() {
	b.calc.warn("backward_deadline", fmt.Sprintf(
		"Prazo contado para trás a partir de %s (dia do evento excluído): %d dia(s) útil(eis), pulando fins de "+
			"semana, feriados, dias sem expediente, suspensões de prazos e o recesso do Art. 220 CPC. A data nunca é "+
			"adiada; se o juízo fixou outra antecedência ou contagem em dias corridos, prevalece o despacho.",
		formatDateBR(b.event), b.req.Length))
}
