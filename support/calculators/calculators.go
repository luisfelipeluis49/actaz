package calculators

import "time"

// UsePermission gates every calculator (`calculadoras.usar`).
const UsePermission = "calculadoras.usar"

// Limits of the inputs.
const (
	MaxAmountCents     int64 = 10_000_000_000 // R$ 100 000 000,00
	MaxMonthlyRate     Ratio = 100_000        // 10% a month
	MaxInstallmentMths       = 360
	MaxIndexMonths     int64 = 600
	MaxPeriodDays      int64 = 365 * 60
	// CommercialMonthDays is the month used for pro-rata and monthly interest
	// (TODO(legal), ADR 0070).
	CommercialMonthDays int64 = 30
)

// Error is a validation failure: Field names the input and Reason is a stable
// key the HTTP layer translates to pt-BR.
type Error struct{ Field, Reason string }

func (e Error) Error() string { return e.Field + ": " + e.Reason }

// CheckAmount rejects zero, negative and absurd amounts.
func CheckAmount(field string, cents int64) (int64, error) {
	if cents < 1 || cents > MaxAmountCents {
		return 0, Error{field, "amount"}
	}

	return cents, nil
}

// CheckMonthlyRate accepts a rate from 0% up to the monthly cap.
func CheckMonthlyRate(field string, rate Ratio) (Ratio, error) {
	if rate < 0 || rate > MaxMonthlyRate {
		return 0, Error{field, "rate"}
	}

	return rate, nil
}

// ISODate is yyyy-mm-dd for JSON output.
func ISODate(d time.Time) string { return d.Format(time.DateOnly) }

// DaysBetween is the whole civil days from `from` to `to` (negative when `to`
// is earlier). Dates are civil dates; the zone and the time of day are ignored.
func DaysBetween(from, to time.Time) int64 {
	return dayNumber(to) - dayNumber(from)
}

func dayNumber(d time.Time) int64 {
	utc := time.Date(d.Year(), d.Month(), d.Day(), 0, 0, 0, 0, time.UTC)

	return utc.Unix() / 86_400
}

// AddMonthsClamped moves anchor by months calendar months, keeping its day when
// the target month has it and otherwise clamping to that month's last day (31
// Jan + 1 month is 28/29 Feb). Unlike Civil Code art. 132 §3º it never rolls into
// the next month, because a renewal must not slip past its month.
func AddMonthsClamped(anchor time.Time, months int64) time.Time {
	total := int64(anchor.Year())*12 + int64(anchor.Month()) - 1 + months
	year, month := total/12, total%12
	if month < 0 {
		year, month = year-1, month+12
	}
	first := time.Date(int(year), time.Month(month+1), 1, 0, 0, 0, 0, time.UTC)
	last := first.AddDate(0, 1, -1).Day()

	return time.Date(first.Year(), first.Month(), min(anchor.Day(), last), 0, 0, 0, 0, time.UTC)
}
