package deadlines

import (
	"fmt"
	"time"

	"go.laravel.com/date"
)

const (
	basisArt132     = "Código Civil, Art. 132, caput"
	basisArt132Par3 = "Código Civil, Art. 132, §3º"
)

// substance is one substantive deadline (prazo material, prescricional or
// decadencial) under Código Civil Art. 132.
type substance struct {
	*walk
	req     Request
	calc    *Calculation
	nature  Nature
	start   date.Date
	nominal date.Date
	fatal   date.Date
}

func calculateSubstantive(req Request, cal Calendar) (Calculation, error) {
	if req.Unit == BusinessDays {
		return Calculation{}, ErrSubstantiveRequiresCalendar
	}
	if req.DoubledReason != "" {
		return Calculation{}, ErrDoublingRequiresProcedural
	}
	calc := newCalculation(req)
	s := &substance{
		walk: &walk{cal: cal, court: req.Court}, req: req, calc: &calc,
		nature: req.SubstantiveNature.OrDefault(), start: req.TriggerDate,
	}
	if err := s.compute(); err != nil {
		return Calculation{}, err
	}
	calc.Trail = s.trail

	return calc, nil
}

func (s *substance) compute() error {
	s.step(s.start, StepStartDay, "dia do começo — excluído da contagem", basisArt132)
	if err := s.countNominalEnd(); err != nil {
		return err
	}
	if err := s.extendPastHoliday(); err != nil {
		return err
	}
	s.step(s.fatal, StepFatal, "prazo fatal (vencimento) — prazo material "+s.nature.Label(), "Código Civil, Art. 132")
	s.recessWarning()

	return s.soft()
}

func (s *substance) soft() error {
	soft, clamped, err := SoftTarget(s.fatal, s.req.SoftOffsetDays, s.start, s.court, s.cal)
	if err != nil {
		return err
	}
	s.step(soft, StepSoftTarget,
		fmt.Sprintf("prazo interno — %d dia(s) útil(eis) antes do vencimento", s.req.SoftOffsetDays), "")
	if clamped {
		s.calc.warn("soft_deadline_clamped", "O prazo interno foi ajustado para não ficar antes do início do prazo.")
	}
	s.calc.FatalDate, s.calc.SoftDate = s.fatal, soft

	return nil
}

// countNominalEnd adds the length to the start day: days by simple addition,
// months and years by Art. 132 §3º.
func (s *substance) countNominalEnd() error {
	if s.req.Unit == Days {
		end, err := plusDays(s.start, s.req.Length)
		if err != nil {
			return err
		}
		s.nominal = end
		s.step(end, StepCounted, fmt.Sprintf("%d dia(s) corrido(s) — dia do vencimento incluído", s.req.Length), basisArt132)

		return nil
	}

	return s.countMonths()
}

func (s *substance) countMonths() error {
	months, unit := s.req.Length, "mês(es)"
	if s.req.Unit == Years {
		months, unit = s.req.Length*12, "ano(s)"
	}
	end, exact, err := AddMonths(s.start, months)
	if err != nil {
		return err
	}
	description := fmt.Sprintf("%d %s — vence no dia de igual número ao do início", s.req.Length, unit)
	if !exact {
		description = fmt.Sprintf("%d %s — sem dia de igual número no mês do vencimento, vence no dia imediato",
			s.req.Length, unit)
	}
	s.nominal = end
	s.step(end, StepCounted, description, basisArt132Par3)

	return nil
}

// AddMonths is Código Civil, Art. 132 §3º: "Os prazos de meses e anos expiram
// no dia de igual número do de início, ou no imediato, se faltar exata
// correspondência." It returns the end date and whether the day number existed.
func AddMonths(start date.Date, months int) (date.Date, bool, error) {
	total := start.Year*12 + int(start.Month) - 1 + months
	year, month := floorDiv(total, 12), time.Month(floorMod(total, 12)+1)
	if year > maxYear || year < minYear {
		return start, false, ErrDateOutOfRange
	}
	lastDay := time.Date(year, month+1, 0, 0, 0, 0, 0, time.UTC).Day()
	if start.Day <= lastDay {
		return date.Date{Year: year, Month: month, Day: start.Day}, true, nil
	}
	next, err := nextDay(date.Date{Year: year, Month: month, Day: lastDay})

	return next, false, err
}

func floorDiv(a, b int) int {
	q := a / b
	if a%b != 0 && (a < 0) != (b < 0) {
		q--
	}

	return q
}

func floorMod(a, b int) int { return a - floorDiv(a, b)*b }

// blocks reports whether a day keeps a substantive deadline from ending on it:
// any day without court business for a judicial one, only weekends and civil
// holidays for an extrajudicial one.
func (s *substance) blocks(d date.Date) bool {
	reason, ok := s.reason(d)
	if !ok {
		return false
	}
	if s.nature == Judicial {
		return reason.Kind.ExcludesDay()
	}

	return isCivilNonWorking(reason, d)
}

// extendPastHoliday is Código Civil, Art. 132 §1º: "Se o dia do vencimento cair
// em feriado, considerar-se-á prorrogado o prazo até o seguinte dia útil."
//
// Judicial (filing a case): extended past any day without court business, as
// Art. 975 §1º CPC says for the ação rescisória. Extrajudicial: extended only
// past weekends and civil holidays; a court-only day never extends it (#98,
// item 2).
func (s *substance) extendPastHoliday() error {
	s.fatal = s.nominal
	reason, ok := s.reason(s.nominal)
	if !ok || !reason.Kind.ExcludesDay() {
		return nil
	}
	if s.nature == Extrajudicial && !isCivilNonWorking(reason, s.nominal) {
		s.warnCourtDayNotExtended(reason)

		return nil
	}
	next, err := s.firstOpenDay()
	if err != nil {
		return err
	}
	s.fatal = next
	s.recordExtension(reason)

	return nil
}

// firstOpenDay is the first day after the nominal end that does not block.
// TODO(legal): whether "feriado" in Art. 132 §1º includes Saturdays and
// Sundays, and whether the extension applies to decadência. The unextended
// date stays in the warnings so the conservative date stays visible.
func (s *substance) firstOpenDay() (date.Date, error) {
	candidate := s.nominal
	for range maxWalkDays {
		var err error
		if candidate, err = nextDay(candidate); err != nil {
			return candidate, err
		}
		if !s.blocks(candidate) {
			return candidate, nil
		}
	}

	return candidate, ErrDateOutOfRange
}

func (s *substance) warnCourtDayNotExtended(reason Reason) {
	nominal := formatDateBR(s.nominal)
	s.calc.warn("extrajudicial_court_day_not_extended", fmt.Sprintf(
		"O vencimento (%s) cai em %s, dia sem expediente apenas forense. Prazo extrajudicial só se prorroga por fim "+
			"de semana ou feriado civil (Código Civil, Art. 132, §1º): o vencimento fica mantido. Se esse dia também "+
			"for feriado civil estadual ou municipal, marque o lançamento do calendário como feriado civil, e o prazo "+
			"se prorrogará para o dia útil seguinte; por cautela, considere %s.",
		nominal, reason.Description, nominal))
}

func (s *substance) recordExtension(reason Reason) {
	basis := "Código Civil, Art. 132, §1º"
	if s.nature == Judicial {
		basis = "Código Civil, Art. 132, §1º; Art. 975, §1º, CPC"
	}
	nominal := formatDateBR(s.nominal)
	s.step(s.fatal, StepPostponed, fmt.Sprintf("vencimento em %s (%s) — prorrogado para o dia útil seguinte",
		nominal, reason.Description), basis)
	s.calc.warn("substantive_extension_review", fmt.Sprintf(
		"O vencimento nominal (%s) caiu em %s; aplicada a prorrogação do Art. 132 §1º do Código Civil. A aplicação a "+
			"sábados, domingos e a prazos decadenciais está em revisão jurídica: por cautela, considere %s como "+
			"data-limite.", nominal, reason.Description, nominal))
	if s.nature == Judicial {
		s.warnJudicialExtension(nominal)
	}
}

func (s *substance) warnJudicialExtension(nominal string) {
	s.calc.warn("judicial_substantive_extension", fmt.Sprintf(
		"Prazo material judicial: prorrogado até o primeiro dia útil (%s) porque o vencimento caiu em dia sem "+
			"expediente forense. O Art. 975, §1º, CPC prevê essa prorrogação expressamente para a ação "+
			"rescisória (\"férias forenses, recesso, feriados ou em dia em que não houver expediente "+
			"forense\"); para outros prazos de ajuizamento, como os 120 dias do mandado de segurança (Lei "+
			"12.016/2009, Art. 23), a extensão decorre de entendimento jurisprudencial. Por cautela, considere %s.",
		formatDateBR(s.fatal), nominal))
}

// isCivilNonWorking is a weekend or civil holiday (Código Civil Art. 132 §1º),
// even when a court-only reason is reported for the day.
func isCivilNonWorking(reason Reason, d date.Date) bool {
	return reason.Kind.IsCivilNonWorking() || isWeekend(d)
}

// recessWarning: the Art. 220 CPC suspension (20/12–20/01) covers procedural
// deadlines only (Art. 219 sole paragraph), so a substantive deadline is never
// suspended. Two periods are told apart (#98, item 3): 20/12–06/01, when most
// courts have no business, and 07/01–20/01, when the courts are open (Art. 220
// §1º) and the deadline ends on the exact day.
func (s *substance) recessWarning() {
	if !InRecess(s.fatal) {
		return
	}
	day := formatDateBR(s.fatal)
	closed := s.fatal.Month == time.December || s.fatal.Day <= 6
	switch {
	case closed && s.nature == Extrajudicial:
		s.calc.warn("substantive_ends_in_recess", extrajudicialRecessMessage(day))
	case closed:
		s.calc.warn("substantive_ends_in_recess", judicialRecessMessage(day))
	case s.fatal == s.nominal:
		s.calc.warn("substantive_ends_in_january_suspension", januarySuspensionMessage(day))
	}
}

func extrajudicialRecessMessage(day string) string {
	return "O vencimento (" + day + ") cai entre 20/12 e 06/01. Prazo extrajudicial: o recesso forense e o Art. 220 " +
		"CPC não o prorrogam; só fim de semana ou feriado civil o prorrogam (Código Civil, Art. 132, §1º)."
}

func judicialRecessMessage(day string) string {
	return "O vencimento (" + day + ") cai entre 20/12 e 06/01, período em que a maioria dos tribunais não tem " +
		"expediente (Lei 5.010/1966, Art. 62, I, na Justiça Federal e nos Tribunais Superiores; recesso local nos " +
		"demais). O Art. 220 CPC não suspende prazos materiais. Se o calendário do tribunal não registra o " +
		"recesso, o vencimento não foi prorrogado: por cautela, considere " + day + " e confirme se o ajuizamento " +
		"eletrônico é possível nesse dia."
}

func januarySuspensionMessage(day string) string {
	return "O vencimento (" + day + ") cai entre 07/01 e 20/01: os tribunais funcionam (Art. 220 §1º CPC) e a " +
		"suspensão do Art. 220 vale só para prazos processuais (Art. 219, parágrafo único). O prazo material vence " +
		"no dia exato, sem prorrogação."
}
