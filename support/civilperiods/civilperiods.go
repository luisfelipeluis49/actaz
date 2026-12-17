// Package civilperiods shifts civil dates the way Civil Code art. 132 §3º does.
package civilperiods

import (
	"time"

	"go.laravel.com/date"
)

// AddMonthsCC132 shifts d by months: same day number, or the first day of the
// following month when the target month lacks that day (Rust add_months_cc132).
func AddMonthsCC132(d date.Date, months int) date.Date {
	total := d.Year*12 + int(d.Month) - 1 + months
	year := total / 12
	rem := total % 12
	if rem < 0 {
		year--
		rem += 12
	}
	month := time.Month(rem + 1)
	lastDay := time.Date(year, month+1, 0, 0, 0, 0, 0, time.UTC).Day()
	if d.Day <= lastDay {
		return date.Date{Year: year, Month: month, Day: d.Day}
	}

	return date.Date{Year: year, Month: month, Day: lastDay}.AddDays(1)
}
