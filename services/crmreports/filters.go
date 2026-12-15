package crmreports

import (
	"context"
	"fmt"
	"slices"
	"strconv"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const (
	// MaxMonths is the longest inclusive filter span.
	MaxMonths = 36
	// DefaultMonths is the default trailing month span ending at `ate`.
	DefaultMonths = 12
)

// Channels lists the source channels accepted by the `canal` filter.
var Channels = []string{"manual", "website_form", "website_chatbot", "whatsapp", "client_portal"}

// RawFilters holds the raw query-string filter values.
type RawFilters struct {
	De    *string `json:"de"`
	Ate   *string `json:"ate"`
	Area  *string `json:"area"`
	Canal *string `json:"canal"`
}

// Filters holds the validated inclusive month range and optional dimension filters.
type Filters struct {
	From    date.Date
	To      date.Date
	Area    *string
	Channel *string
}

// De returns the start month as YYYY-MM.
func (f Filters) De() string { return monthLabel(f.From) }

// Ate returns the end month as YYYY-MM.
func (f Filters) Ate() string { return monthLabel(f.To) }

// CurrentMonth returns the first day of the current month in America/Sao_Paulo.
func CurrentMonth(ctx context.Context) date.Date {
	today := date.Of(date.Now(ctx).In(zone.Location))
	return monthStart(today.Year, int(today.Month))
}

// ParseFilters validates raw query filters and returns Filters or a 422 InputError.
func ParseFilters(raw RawFilters, currentMonth date.Date) (Filters, error) {
	var errs validation.Errors
	to, toOK := parseMonthField(raw.Ate, "ate", "Informe o mês final no formato AAAA-MM.", currentMonth, &errs)
	from, fromOK := parseMonthField(raw.De, "de", "Informe o mês inicial no formato AAAA-MM.", addMonths(to, 1-DefaultMonths), &errs)
	if toOK && fromOK {
		checkMonthSpan(from, to, &errs)
	}
	area := parseAllowed(raw.Area, models.PracticeAreas, "area", "Selecione uma área de atuação válida.", &errs)
	channel := parseAllowed(raw.Canal, Channels, "canal", "Selecione uma origem válida.", &errs)
	if len(errs) > 0 {
		return Filters{}, &web.InputError{Fields: errs}
	}

	return Filters{From: from, To: to, Area: area, Channel: channel}, nil
}

func parseMonthField(raw *string, field, msg string, fallback date.Date, errs *validation.Errors) (date.Date, bool) {
	if raw == nil || *raw == "" {
		return fallback, true
	}
	parsed, ok := parseMonth(*raw)
	if !ok {
		*errs = append(*errs, validation.FieldError{Field: field, Messages: []string{msg}})
		return fallback, false
	}

	return parsed, true
}

func checkMonthSpan(from, to date.Date, errs *validation.Errors) {
	span := monthIndex(to) - monthIndex(from) + 1
	if span < 1 {
		*errs = append(*errs, validation.FieldError{Field: "ate", Messages: []string{"O mês final deve ser igual ou posterior ao mês inicial."}})
		return
	}
	if span > MaxMonths {
		*errs = append(*errs, validation.FieldError{Field: "de", Messages: []string{"Escolha um período de até 36 meses."}})
	}
}

func parseAllowed(raw *string, allowed []string, field, msg string, errs *validation.Errors) *string {
	if raw == nil || *raw == "" {
		return nil
	}
	if slices.Contains(allowed, *raw) {
		val := *raw
		return &val
	}
	*errs = append(*errs, validation.FieldError{Field: field, Messages: []string{msg}})

	return nil
}

func parseMonth(value string) (date.Date, bool) {
	if len(value) != 7 || value[4] != '-' || !allASCIIDigits(value[:4]) || !allASCIIDigits(value[5:]) {
		return date.Date{}, false
	}
	year, errY := strconv.Atoi(value[:4])
	month, errM := strconv.Atoi(value[5:])
	if errY != nil || errM != nil || month < 1 || month > 12 {
		return date.Date{}, false
	}

	return monthStart(year, month), true
}

func monthStart(year, month int) date.Date {
	return date.Of(time.Date(year, time.Month(month), 1, 0, 0, 0, 0, time.UTC))
}

func allASCIIDigits(s string) bool {
	for i := range len(s) {
		if s[i] < '0' || s[i] > '9' {
			return false
		}
	}

	return true
}

func monthIndex(d date.Date) int { return d.Year*12 + int(d.Month) - 1 }

func addMonths(d date.Date, delta int) date.Date {
	idx := monthIndex(d) + delta
	year := idx / 12
	rem := idx % 12
	if rem < 0 {
		year--
		rem += 12
	}

	return monthStart(year, rem+1)
}

func monthRange(from, to date.Date) []date.Date {
	span := monthIndex(to) - monthIndex(from) + 1
	out := make([]date.Date, 0, span)
	for i := range span {
		out = append(out, addMonths(from, i))
	}

	return out
}

func monthLabel(d date.Date) string { return fmt.Sprintf("%04d-%02d", d.Year, d.Month) }
