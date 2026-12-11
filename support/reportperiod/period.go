// Package reportperiod parses the month range of the reports (`de` and `ate`,
// AAAA-MM): the CRM reports and the jurimetrics page share it. The span is at
// most 36 months and defaults to the 12 months ending in the current month.
package reportperiod

import (
	"fmt"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/validation"
)

// Month limits of the range.
const (
	DefaultMonths = 12
	MaxMonths     = 36
)

// Period is the parsed range: From and To are the first days of the first and
// the last month, Until is the first day after To (the half-open end).
type Period struct {
	From, To, Until date.Date
}

// De is the first month as AAAA-MM.
func (p Period) De() string { return month(p.From) }

// Ate is the last month as AAAA-MM.
func (p Period) Ate() string { return month(p.To) }

func month(d date.Date) string { return fmt.Sprintf("%04d-%02d", d.Year, int(d.Month)) }

// ParseMonth reads AAAA-MM as the first day of that month.
func ParseMonth(text string) (date.Date, bool) {
	parsed, err := time.Parse("2006-01", text)
	if err != nil {
		return date.Date{}, false
	}

	return date.Date{Year: parsed.Year(), Month: parsed.Month(), Day: 1}, true
}

// Index is the month's position on a continuous scale, so months subtract.
func Index(d date.Date) int { return d.Year*12 + int(d.Month) - 1 }

// AddMonths moves a first-of-month date by n months.
func AddMonths(d date.Date, n int) date.Date {
	index := Index(d) + n

	return date.Date{Year: index / 12, Month: time.Month(index%12 + 1), Day: 1}
}

// Parse reads the optional `de` and `ate` (nil means absent). currentMonth is
// the first day of the current month in São Paulo, the default `ate`. Errors
// carry pt-BR messages keyed by the query field.
func Parse(de, ate *string, currentMonth date.Date) (Period, validation.Errors) {
	var errs validation.Errors
	to, toOK := monthOr(ate, currentMonth, "ate", "Informe o mês final no formato AAAA-MM.", &errs)
	from, fromOK := AddMonths(to, 1-DefaultMonths), true
	if de != nil {
		from, fromOK = monthOr(de, to, "de", "Informe o mês inicial no formato AAAA-MM.", &errs)
	}
	if toOK && fromOK {
		errs = append(errs, spanError(from, to)...)
	}

	return Period{From: from, To: to, Until: AddMonths(to, 1)}, errs
}

// monthOr parses a present month, or reports an error and falls back.
func monthOr(text *string, fallback date.Date, field, message string, errs *validation.Errors) (date.Date, bool) {
	if text == nil {
		return fallback, true
	}
	if parsed, ok := ParseMonth(*text); ok {
		return parsed, true
	}
	*errs = append(*errs, validation.FieldError{Field: field, Messages: []string{message}})

	return fallback, false
}

// spanError checks the range is not backwards and at most 36 months.
func spanError(from, to date.Date) validation.Errors {
	span := Index(to) - Index(from) + 1
	switch {
	case span < 1:
		return validation.Errors{{Field: "ate", Messages: []string{"O mês final deve ser igual ou posterior ao mês inicial."}}}
	case span > MaxMonths:
		return validation.Errors{{Field: "de", Messages: []string{"Escolha um período de até 36 meses."}}}
	}

	return nil
}
