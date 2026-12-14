package publications

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

const (
	// RecheckBusinessDays are re-queried on every run, to pick up late items and
	// cancellations (spike 0007 §1.2: cancellations "Pode levar algumas horas
	// para refletir em todas as pesquisas").
	RecheckBusinessDays = 3
	// CaseCatchUpDays are the calendar days covered by the weekly CNJ-number
	// catch-up: a full week plus a margin for one failed run.
	CaseCatchUpDays = 8
)

// Plan is the range of one import run.
type Plan struct {
	// From..To is the OAB queries' range (the re-check window).
	From, To date.Date
	// CaseFrom starts the CNJ-number queries' range, when they run. They are a
	// weekly catch-up, so they cover the whole week since the previous run.
	CaseFrom *date.Date
}

// DailyPlan queries OABs from RecheckBusinessDays business days before today;
// on catch-up days, CNJ numbers from CaseCatchUpDays calendar days before.
func DailyPlan(today date.Date, includeCaseQueries bool) Plan {
	from := RecheckStart(today, RecheckBusinessDays)
	plan := Plan{From: from, To: today}
	if includeCaseQueries {
		caseFrom := today.AddDays(-CaseCatchUpDays)
		if from.Before(caseFrom) {
			caseFrom = from
		}
		plan.CaseFrom = &caseFrom
	}

	return plan
}

// RecheckStart walks back businessDays business days (national calendar;
// weekends and national holidays skipped). It is a fetch window, not a
// deadline, so no court calendar is needed.
func RecheckStart(today date.Date, businessDays int) date.Date {
	day := today
	for remaining := businessDays; remaining > 0; {
		day = day.AddDays(-1)
		if !deadlines.IsExcluded(deadlines.National{}, courtref.Ref{}, day) {
			remaining--
		}
	}

	return day
}
