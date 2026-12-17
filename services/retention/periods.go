// Package retention holds the retention periods and erasure of #105 (ADR 0019).
//
// "Five years" is civil-calendar arithmetic, not a procedural deadline: no
// court calendar, no business days. A period anchored on 29/02 ends on 01/03
// when the destination year has no 29/02 (CC art. 132 §3º). Data is kept
// through the last day of the period and purged from the next day on.
package retention

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/services/crmretention"
)

// Years is the length of every retention period of #81 F5.
const Years = 5

// EndsOn is the last day of a five-year period that starts on anchor.
func EndsOn(anchor date.Date) date.Date {
	return crmretention.AddYearsCC132(anchor, Years)
}

// Cutoff is the date before which anything anchored is past its period today.
func Cutoff(today date.Date) date.Date {
	candidate := crmretention.AddYearsCC132(today, -Years)
	if previous := candidate.AddDays(-1); !EndsOn(previous).Before(today) {
		return previous
	}

	return candidate
}
