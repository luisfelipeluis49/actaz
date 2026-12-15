// Package obligations implements document and contract expiration and obligation alerts (#68, ADR 0067).
package obligations

import (
	"fmt"
	"slices"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const (
	// SubjectType is the activity log subject type for obligations.
	SubjectType = "DocumentObligation"
	// NotificationKind is the in-app notification kind for obligation alerts.
	NotificationKind = "vencimento.alerta"
	// SweepLockKey is the PostgreSQL advisory lock key for the daily obligation sweep.
	SweepLockKey int64 = 0x4143_5441_5a00_0068
	// MaxLeadDays is the maximum lead time in days before a due date.
	MaxLeadDays int64 = 90
	// MaxLeadTimes is the maximum number of lead times per obligation.
	MaxLeadTimes      = 6
	overduePeriodDays = 7
)

var kindLabels = map[string]string{
	models.KindVencimentoDocumento: "Vencimento de documento",
	models.KindRenovacaoContrato:   "Renovação de contrato",
	models.KindValidadeProcuracao:  "Validade de procuração",
	models.KindValidadeCertidao:    "Validade de certidão",
	models.KindObrigacaoPagamento:  "Obrigação de pagamento",
	models.KindObrigacaoEntrega:    "Obrigação de entrega",
}

func dayNumber(d date.Date) int64 {
	y0, m0, d0 := int64(d.Year), int64(d.Month), int64(d.Day)
	a := (14 - m0) / 12
	y := y0 + 4800 - a
	m := m0 + 12*a - 3

	return d0 + (153*m+2)/5 + 365*y + y/4 - y/100 + y/400 - 32045
}

// DaysBetween returns whole civil days from `from` to `to` (negative when `to` is earlier).
func DaysBetween(from, to date.Date) int64 {
	return dayNumber(to) - dayNumber(from)
}

// AddMonthsClamped moves anchor by months, clamping to the target month's last day so series never drift.
func AddMonthsClamped(anchor date.Date, months int64) date.Date {
	total := int64(anchor.Year)*12 + int64(anchor.Month-1) + months
	year := total / 12
	rem := total % 12
	if rem < 0 {
		year--
		rem += 12
	}
	month := time.Month(rem + 1)
	lastDay := time.Date(int(year), month+1, 0, 0, 0, 0, 0, time.UTC).Day()

	return date.Date{Year: int(year), Month: month, Day: min(anchor.Day, lastDay)}
}

// OccurrenceDueOn computes the due date of occurrence index (0-based) from seriesStart, or nil if stopped/invalid.
func OccurrenceDueOn(start date.Date, kind string, interval *int32, index int32, endsOn *date.Date) *date.Date {
	if index < 0 {
		return nil
	}
	due, ok := computeOccurrence(start, kind, interval, int64(index))
	if !ok {
		return nil
	}
	if endsOn != nil && due.After(*endsOn) {
		return nil
	}

	return &due
}

func computeOccurrence(start date.Date, kind string, interval *int32, idx int64) (date.Date, bool) {
	switch kind {
	case models.RecurrenceNone:
		return start, idx == 0
	case models.RecurrenceMonthly:
		return AddMonthsClamped(start, idx), true
	case models.RecurrenceYearly:
		return AddMonthsClamped(start, idx*12), true
	case models.RecurrenceCustomDays:
		if interval == nil {
			return date.Date{}, false
		}
		return start.AddDays(int(*interval) * int(idx)), true
	default:
		return date.Date{}, false
	}
}

// AlertSlot returns the alert slot applicable on today for dueOn, or nil if no alert is due.
func AlertSlot(dueOn, today date.Date, leads []int64) *int64 {
	daysUntil := DaysBetween(today, dueOn)
	if daysUntil < 0 {
		slot := -((-daysUntil + overduePeriodDays - 1) / overduePeriodDays)
		return &slot
	}
	if daysUntil == 0 {
		var zero int64
		return &zero
	}

	return tightestLead(daysUntil, leads)
}

func tightestLead(daysUntil int64, leads []int64) *int64 {
	var best *int64
	for _, lead := range leads {
		if lead >= daysUntil && (best == nil || lead < *best) {
			v := lead
			best = &v
		}
	}

	return best
}

// ParseLeadDays parses comma-separated lead times (1..90, at most 6), sorted ascending.
func ParseLeadDays(text string) ([]int64, error) {
	values := []int64{}
	for part := range strings.SplitSeq(text, ",") {
		if err := appendLeadDay(&values, strings.TrimSpace(part)); err != nil {
			return nil, err
		}
	}
	if len(values) == 0 {
		return nil, httperr.Field("lead_days", "Informe ao menos um aviso em dias.")
	}
	if len(values) > MaxLeadTimes {
		return nil, httperr.Field("lead_days", "Informe no máximo seis avisos.")
	}
	slices.Sort(values)

	return values, nil
}

func appendLeadDay(values *[]int64, part string) error {
	if part == "" {
		return nil
	}
	v, err := strconv.ParseInt(part, 10, 64)
	if err != nil {
		return httperr.Field("lead_days", "Informe os avisos em dias, separados por vírgula.")
	}
	if v < 1 || v > MaxLeadDays {
		return httperr.Field("lead_days", "Cada aviso deve ficar entre 1 e 90 dias antes do vencimento.")
	}
	if !slices.Contains(*values, v) {
		*values = append(*values, v)
	}

	return nil
}

// LeadsOf returns the parsed lead times for an obligation, falling back to DefaultLeadDays.
func LeadsOf(ob models.DocumentObligation) []int64 {
	if leads, err := ParseLeadDays(ob.LeadDays); err == nil {
		return leads
	}
	leads, _ := ParseLeadDays(models.DefaultLeadDays)

	return leads
}

// KindLabel returns the pt-BR display label for an obligation kind.
func KindLabel(kind string) string {
	if label, ok := kindLabels[kind]; ok {
		return label
	}

	return "Outro vencimento"
}

// AlertBody formats the pt-BR notification body without exposing title, notes, or document content.
func AlertBody(daysUntil int64, dueOn date.Date) string {
	formatted := dueOn.Format("02/01/2006")
	if daysUntil == 0 {
		return fmt.Sprintf("Vence hoje (%s).", formatted)
	}
	if daysUntil > 0 {
		return fmt.Sprintf("Vence em %d %s (%s).", daysUntil, dayWord(daysUntil), formatted)
	}
	overdue := -daysUntil

	return fmt.Sprintf("Vencido em %s, há %d %s.", formatted, overdue, dayWord(overdue))
}

func dayWord(n int64) string {
	if n == 1 {
		return "dia"
	}

	return "dias"
}
