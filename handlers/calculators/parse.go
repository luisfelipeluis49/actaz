package calculators

import (
	"errors"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/web"

	calc "github.com/luisfelipeluis49/actaz/support/calculators"
	"github.com/luisfelipeluis49/actaz/support/money"
)

// refusal carries the 422 response a bad field produces.
type refusal struct{ response *web.Response }

func (refusal) Error() string { return "calculator input refused" }

func refuse(field, message string) error { return refusal{web.Invalid(field, message)} }

// asResponse turns a refusal or a calculator failure into the response to send.
func asResponse(err error) *web.Response {
	var r refusal
	if errors.As(err, &r) {
		return r.response
	}
	var failure calc.Error
	if errors.As(err, &failure) {
		return web.Invalid(failure.Field, calcMessage(failure))
	}

	return web.Fail(err)
}

func moneyField(field, value string) (int64, error) {
	cents, ok := money.ParseBRL(value)
	if !ok {
		return 0, refuse(field, "Informe um valor em reais, como 1.234,56.")
	}

	return calc.CheckAmount(field, cents)
}

func optionalMoney(field, value string) (int64, error) {
	if strings.TrimSpace(value) == "" {
		return 0, nil
	}

	return moneyField(field, value)
}

func dateField(field, value string) (time.Time, error) {
	d, err := time.Parse(time.DateOnly, strings.TrimSpace(value))
	if err != nil {
		return d, refuse(field, "Informe uma data válida.")
	}

	return d, nil
}

func percentField(field, value string) (calc.Ratio, error) {
	ratio, ok := calc.ParsePercent(value)
	if !ok {
		return 0, refuse(field, "Informe um percentual com até quatro casas, como 1,5.")
	}

	return ratio, nil
}

const (
	minIndexYear = 1900
	maxIndexYear = 2200
)

// parseIndices reads `MM/AAAA | taxa %` lines. Blank lines are skipped; any
// other shape is an error.
func parseIndices(value string) ([]calc.MonthlyIndex, error) {
	var indices []calc.MonthlyIndex
	for _, line := range strings.Split(value, "\n") {
		line = strings.TrimSpace(line)
		if line == "" {
			continue
		}
		entry, ok := parseIndexLine(line)
		if !ok {
			return nil, refuse("indices", "Use o formato MM/AAAA | taxa, uma linha por mês.")
		}
		indices = append(indices, entry)
	}

	return indices, nil
}

func parseIndexLine(line string) (calc.MonthlyIndex, bool) {
	monthText, rateText, found := strings.Cut(line, "|")
	monthPart, yearPart, slash := strings.Cut(strings.TrimSpace(monthText), "/")
	month, monthErr := strconv.ParseUint(strings.TrimSpace(monthPart), 10, 32)
	year, yearErr := strconv.ParseInt(strings.TrimSpace(yearPart), 10, 32)
	rate, rateOK := calc.ParsePercent(rateText)
	if !found || !slash || monthErr != nil || yearErr != nil || !rateOK ||
		month < 1 || month > 12 || year < minIndexYear || year > maxIndexYear {
		return calc.MonthlyIndex{}, false
	}

	return calc.MonthlyIndex{Year: int(year), Month: int(month), Rate: rate}, true
}

// reasonMessages are the pt-BR texts by failure reason.
var reasonMessages = map[string]string{
	"order":        "A data final deve ser igual ou posterior à data inicial.",
	"period":       "O período é longo demais para este cálculo.",
	"index_months": "Informe exatamente um índice por mês: do mês seguinte ao inicial até o mês final.",
	"rate":         "Informe uma taxa de 0% a 10% ao mês.",
	"months":       "Informe entre 1 e 360 parcelas.",
	"amount":       "Informe um valor maior que zero e dentro do limite do sistema.",
	"overflow":     "Valores grandes demais para este cálculo. Reduza o valor ou o prazo.",
}

// calcMessage maps a calculator failure to the pt-BR message for its field.
func calcMessage(e calc.Error) string {
	if e.Field == "percent" && e.Reason == "rate" {
		return "Informe um percentual maior que zero e de até 100%."
	}
	if message, ok := reasonMessages[e.Reason]; ok {
		return message
	}

	return "Valor inválido."
}

// reader parses form fields in order and keeps the first failure, so a handler
// reads every field and checks once.
type reader struct{ err error }

func (f *reader) money(field, value string) int64 {
	if f.err != nil {
		return 0
	}
	v, err := moneyField(field, value)
	f.err = err

	return v
}

func (f *reader) optionalMoney(field, value string) int64 {
	if f.err != nil {
		return 0
	}
	v, err := optionalMoney(field, value)
	f.err = err

	return v
}

func (f *reader) date(field, value string) time.Time {
	if f.err != nil {
		return time.Time{}
	}
	v, err := dateField(field, value)
	f.err = err

	return v
}

func (f *reader) percent(field, value string) calc.Ratio {
	if f.err != nil {
		return 0
	}
	v, err := percentField(field, value)
	f.err = err

	return v
}
