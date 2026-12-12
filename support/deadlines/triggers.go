package deadlines

import (
	"fmt"

	"go.laravel.com/date"
)

// tacitIntimationDays is Lei 11.419/2006, Art. 5º §3º: "em até 10 (dez) dias
// corridos contados da data do envio da intimação".
const tacitIntimationDays = 10

// citationFirstCountedDay is CPC Art. 231 IX: "o quinto dia útil seguinte à
// confirmação […] do recebimento da citação realizada por meio eletrônico".
// Read as the first counted day, so the excluded start day is the 4th business
// day (earlier reading).
const citationFirstCountedDay = 5

const citationBasis = "Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B"

var doublingConditions = map[DoubledReason]string{
	CoPartiesDistinctCounsel: "Art. 229 CPC: a contagem em dobro não se aplica a processos em autos eletrônicos " +
		"(§2º, vedação legal expressa) e cessa se, havendo apenas 2 réus, a defesa for oferecida por apenas um " +
		"deles (§1º). Também não se aplica nos Juizados Especiais da Lei 9.099/1995 (vedação jurisprudencial, pela " +
		"celeridade do rito; não há artigo de lei). Confirme antes de usar.",
	PublicProsecutor: "Art. 180 §2º CPC: não há contagem em dobro quando a lei estabelecer prazo próprio para o " +
		"Ministério Público. O prazo conta da intimação pessoal.",
	PublicTreasury: "Art. 183 §2º CPC: não há contagem em dobro quando a lei estabelecer, de forma expressa, prazo " +
		"próprio para o ente público, como a impugnação ao cumprimento de sentença (Art. 535 CPC, 30 dias), os " +
		"embargos à execução (Art. 910 CPC, 30 dias) e as informações da autoridade coatora no mandado de " +
		"segurança (Lei 12.016/2009, Art. 7º, I, 10 dias). Nos Juizados Especiais Federais e da Fazenda Pública há " +
		"vedação legal expressa (Leis 10.259/2001 art. 9º e 12.153/2009 art. 7º: \"Não haverá prazo " +
		"diferenciado\"). No controle concentrado de constitucionalidade há vedação jurisprudencial (STF; não há " +
		"artigo de lei). O prazo conta da intimação pessoal.",
	PublicDefender: "Art. 186 §4º CPC: não há contagem em dobro quando a lei estabelecer prazo próprio para a " +
		"Defensoria Pública. O prazo conta da intimação pessoal.",
}

// intimationDate is the date the party is deemed notified, before the Art. 224
// §1º boundary adjustment.
func (p *procedure) intimationDate() (date.Date, error) {
	switch p.req.TriggerKind {
	case Availability:
		return p.availability()
	case Publication:
		return p.publication(), nil
	case Intimation:
		return p.consultation()
	case TacitElectronic:
		return p.tacit()
	case ElectronicCitationConfirmed:
		return p.citation()
	case Manual:
		return p.manual(), nil
	default:
		return date.Date{}, ErrInvalidBackwardDeadline
	}
}

func (p *procedure) availability() (date.Date, error) {
	trigger := p.req.TriggerDate
	p.step(trigger, StepTrigger, "disponibilização no Diário da Justiça eletrônico", "")
	publication, err := p.nextBusinessDayAfter(trigger)
	if err != nil {
		return trigger, err
	}
	p.step(publication, StepPublication, "data da publicação — primeiro dia útil seguinte ao da disponibilização",
		"Art. 224 §2º CPC; Lei 11.419/2006, Art. 4º §3º")
	p.calc.PublicationDate = &publication

	return publication, nil
}

func (p *procedure) publication() date.Date {
	trigger := p.req.TriggerDate
	p.step(trigger, StepPublication, "data da publicação", "Art. 231, VII, CPC")
	if p.excluded(trigger) {
		p.calc.warn("publication_on_non_working_day", fmt.Sprintf(
			"A data de publicação informada (%s) não é dia útil; pela regra do Art. 224 §2º CPC a publicação é "+
				"sempre um dia útil. Confira a data.", formatDateBR(trigger)))
	}
	p.calc.PublicationDate = &trigger

	return trigger
}

func (p *procedure) consultation() (date.Date, error) {
	trigger := p.req.TriggerDate
	p.step(trigger, StepTrigger, "intimação (consulta ao teor da intimação)", "Lei 11.419/2006, Art. 5º §1º")
	if !p.excluded(trigger) {
		return trigger, nil
	}
	moved, err := p.nextBusinessDayAfter(trigger)
	if err != nil {
		return trigger, err
	}
	p.step(moved, StepPostponed,
		"consulta em dia não útil — intimação considerada no primeiro dia útil seguinte", "Lei 11.419/2006, Art. 5º §2º")

	return moved, nil
}

// tacit: TODO(legal): whether a 10th day on a non-working day (or in the Art.
// 220 recess) shifts the tacit intimation, and how the Domicílio Judicial
// Eletrônico rules (spike #7) change it. No shift = earlier date.
func (p *procedure) tacit() (date.Date, error) {
	trigger := p.req.TriggerDate
	p.step(trigger, StepTrigger, "envio da intimação eletrônica", "Lei 11.419/2006, Art. 5º §3º")
	tacit, err := plusDays(trigger, tacitIntimationDays)
	if err != nil {
		return trigger, err
	}
	p.step(tacit, StepTrigger, "intimação tácita — término dos 10 dias corridos sem consulta", "Lei 11.419/2006, Art. 5º §3º")
	p.calc.warn("tacit_intimation_review",
		"Intimação tácita (Lei 11.419/2006, Art. 5º §3º): considerada realizada ao fim de 10 dias corridos do envio, "+
			"sem prorrogação. As regras do Domicílio Judicial Eletrônico estão em revisão jurídica.")

	return tacit, nil
}

func (p *procedure) manual() date.Date {
	trigger := p.req.TriggerDate
	p.step(trigger, StepTrigger, "dia do começo informado manualmente", "Art. 231 CPC")
	p.calc.warn("manual_trigger",
		"Data de início informada manualmente: confira se corresponde ao dia do começo do prazo (Art. 231 CPC).")

	return trigger
}

// citation handles a confirmed electronic citation (#98, item 5): the start
// day is the 4th business day after the confirmation, and the 5th is the first
// counted day.
func (p *procedure) citation() (date.Date, error) {
	trigger := p.req.TriggerDate
	p.step(trigger, StepTrigger, "confirmação do recebimento da citação eletrônica", citationBasis)
	confirmed, err := p.confirmedDay(trigger)
	if err != nil {
		return trigger, err
	}
	// TODO(legal): the 5 business days count every day the calendar does not
	// exclude, including Art. 220 recess and court-suspension days (courts work
	// then): the earlier reading.
	start, err := p.businessDaysAfter(confirmed)
	if err != nil {
		return trigger, err
	}
	if err := p.citationNotes(start); err != nil {
		return trigger, err
	}

	return start, nil
}

func (p *procedure) citationNotes(start date.Date) error {
	fifth, err := p.peekNextBusinessDay(start)
	if err != nil {
		return err
	}
	p.calc.warn("electronic_citation_reading", citationReading(fifth))

	return p.warnFifthDaySuspended(fifth)
}

// businessDaysAfter steps to the 4th business day after the confirmation.
func (p *procedure) businessDaysAfter(confirmed date.Date) (date.Date, error) {
	start := confirmed
	for n := 1; n < citationFirstCountedDay; n++ {
		var err error
		if start, err = p.nextBusinessDayAfter(start); err != nil {
			return start, err
		}
		p.step(start, StepTrigger, fmt.Sprintf("%dº dia útil após a confirmação", n), "Art. 231, IX, CPC")
	}

	return start, nil
}

// confirmedDay moves a confirmation on a non-business day to the next business
// day (Res. CNJ 455/2022 Art. 20 §1º; Lei 11.419/2006 Art. 5º §2º).
func (p *procedure) confirmedDay(trigger date.Date) (date.Date, error) {
	if !p.excluded(trigger) {
		return trigger, nil
	}
	confirmed, err := p.nextBusinessDayAfter(trigger)
	if err != nil {
		return trigger, err
	}
	p.step(confirmed, StepPostponed, "confirmação em dia não útil — considerada no primeiro dia útil seguinte",
		"Res. CNJ 455/2022, Art. 20, §1º; Lei 11.419/2006, Art. 5º §2º")

	return confirmed, nil
}

func citationReading(fifth date.Date) string {
	return fmt.Sprintf(
		"Citação eletrônica confirmada (Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B: \"o prazo para "+
			"resposta começa a correr no quinto dia útil seguinte à confirmação\"): o 5º dia útil após a confirmação "+
			"(%s) foi tratado como o primeiro dia contado (leitura mais cedo). Pela leitura literal do Art. 231, IX, "+
			"com o Art. 224, o 5º dia útil seria o dia do começo, excluído, e o prazo terminaria um dia útil depois.",
		formatDateBR(fifth))
}

// suspended is a recess day or a court suspension of deadlines.
func (w *walk) suspended(d date.Date) bool {
	return InRecess(d) || w.hasKind(d, DeadlineSuspension)
}

// warnFifthDaySuspended: #103, I5: recess and suspension days count among the 5,
// but if the 5th falls in one of them the counting starts on the first business
// day after it.
func (p *procedure) warnFifthDaySuspended(fifth date.Date) error {
	if !p.suspended(fifth) {
		return nil
	}
	first := fifth
	for range maxWalkDays {
		if !p.suspended(first) && !p.excluded(first) {
			break
		}
		var err error
		if first, err = nextDay(first); err != nil {
			return err
		}
	}
	p.calc.warn("electronic_citation_fifth_day_suspended", fmt.Sprintf(
		"O 5º dia útil após a confirmação (%s) cai no recesso forense ou numa suspensão de prazos: a contagem "+
			"começa no primeiro dia útil seguinte, %s.", formatDateBR(fifth), formatDateBR(first)))

	return nil
}
