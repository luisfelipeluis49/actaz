// Package stallperiods holds the statutory stall periods (#106; #81 round 2,
// G3): which legal alerts a case should have today. It is pure date logic, no
// database: the daily sweep feeds it the case and its last movement and turns
// the result into stagnation_alerts rows. Alerts are reminders only: nothing
// here changes the case, its status or its deadlines.
//
// Periods are counted in calendar days and years, not business days. CPC
// Art. 219 counts business days only for "prazos processuais"; these are lapses
// of inactivity (Art. 485 II/III) and substantive periods (prescrição, CPC Art.
// 921, Lei 6.830/1980 Art. 40). Years follow Código Civil Art. 132 §3º: they end
// on the day of the same number, or the next day when the month lacks it.
package stallperiods

import (
	"slices"
	"time"

	"go.laravel.com/date"
)

// Enforcement kinds.
const (
	EnforcementExecution = "execution"
	EnforcementSentence  = "sentence_enforcement"
	EnforcementTax       = "tax_enforcement"
)

// EnforcementKinds lists the accepted kinds.
var EnforcementKinds = []string{EnforcementExecution, EnforcementSentence, EnforcementTax}

// Statutory alert kinds.
const (
	KindStalledYear  = "cpc_485_ii"
	KindAbandonment  = "cpc_485_iii"
	KindSuspension   = "enforcement_suspension"
	KindPrescription = "intercurrent_prescription"
)

// Stages of the suspension and prescription alerts.
const (
	StageSuspensionWarning = "330"
	StageSuspensionEnd     = "end"
	StagePrescription      = "reached"
)

// Thresholds, in calendar days.
var (
	// StalledYearDays: days without movement for the "next to" and "over" one year alerts.
	StalledYearDays = []int{300, 365}
	// AbandonmentDays: days an act has been pending on the plaintiff.
	AbandonmentDays = []int{20, 30}
	// PrescriptionWarningDays: days before the prescription date.
	PrescriptionWarningDays = []int{180, 90, 30}
)

const (
	// SuspensionWarningDays after the milestone fires the first suspension alert. The issue's example puts it 30
	// days before the end (336 days in a leap year); the literal 330 is the earlier date and is used.
	SuspensionWarningDays = 330
	// TaxPrescriptionYears is the prescription of the tax claim (CTN Art. 174), used when the lawyer gives none.
	TaxPrescriptionYears = 5
	// MinPrescriptionYears and MaxPrescriptionYears bound the lawyer's period.
	MinPrescriptionYears = 1
	MaxPrescriptionYears = 20
)

// Lei14195Effective is the day Lei 14.195/2021 gave CPC Art. 921 its current
// §§ 4º-7º (DOU 27/08/2021; Art. 58 V makes it effective on publication).
var Lei14195Effective = date.Date{Year: 2021, Month: time.August, Day: 27}

// Facts are the case facts the rules read (dates and enums, never sealed text).
type Facts struct {
	Status                     string
	Judicial                   bool
	Phase                      string
	EnforcementKind            string
	OpenedOn                   *date.Date
	UnsuccessfulAttemptKnownOn *date.Date
	PrescriptionYears          *int
	PlaintiffPendingSince      *date.Date
}

// Alert is a statutory alert the case should have today.
type Alert struct {
	Kind  string
	Stage string
	// ReferenceOn is the date counted from: last movement (485 II), pending since (485 III) or the milestone.
	ReferenceOn date.Date
	// Days run from ReferenceOn to today.
	Days int
	// Threshold is the days from ReferenceOn to the day this stage fires.
	Threshold int
	// LegalDate is the statutory date the alert points at.
	LegalDate date.Date
}

// Dates are the suspension and prescription dates of an enforcement case.
type Dates struct {
	Milestone         date.Date  `json:"milestone"`
	SuspensionWarning date.Date  `json:"suspension_warning"`
	SuspensionEnd     date.Date  `json:"suspension_end"`
	Prescription      *date.Date `json:"prescription"`
	PrescriptionYears *int       `json:"prescription_years"`
}

// Note says why a case gets a warning instead of (or besides) its alerts.
type Note string

// Notes the case page shows.
const (
	NoteBeforeLei14195           Note = "before_lei_14195"
	NoteOpenedOnMissing          Note = "opened_on_missing"
	NotePrescriptionYearsMissing Note = "prescription_years_missing"
)

// AddYears is date plus years under Código Civil Art. 132 §3º: the same day
// number, or the next day when the target month lacks it (29/02 + 1 year = 01/03).
func AddYears(d date.Date, years int) date.Date {
	return date.Of(time.Date(d.Year+years, d.Month, d.Day, 0, 0, 0, 0, time.UTC))
}

// AddDays is date plus calendar days.
func AddDays(d date.Date, days int) date.Date { return d.AddDays(days) }

// DaysBetween is whole calendar days from from to to (negative when to is earlier).
func DaysBetween(from, to date.Date) int { return from.DaysUntil(to) }

func isEnforcement(kind string) bool { return slices.Contains(EnforcementKinds, kind) }

func isCPC921(kind string) bool { return kind == EnforcementExecution || kind == EnforcementSentence }

// PrescriptionYears is the lawyer's period, or 5 for a tax enforcement.
func PrescriptionYears(f Facts) *int {
	if f.PrescriptionYears != nil {
		return f.PrescriptionYears
	}
	if f.EnforcementKind == EnforcementTax {
		years := TaxPrescriptionYears

		return &years
	}

	return nil
}

// EnforcementDates are the dates of an enforcement with a recorded milestone.
func EnforcementDates(f Facts) *Dates {
	if !isEnforcement(f.EnforcementKind) || f.UnsuccessfulAttemptKnownOn == nil {
		return nil
	}
	milestone := *f.UnsuccessfulAttemptKnownOn
	dates := &Dates{
		Milestone:         milestone,
		SuspensionWarning: AddDays(milestone, SuspensionWarningDays),
		SuspensionEnd:     AddYears(milestone, 1),
		PrescriptionYears: PrescriptionYears(f),
	}
	if dates.PrescriptionYears != nil {
		end := AddYears(milestone, 1+*dates.PrescriptionYears)
		dates.Prescription = &end
	}

	return dates
}

// RegimeNotes are the notes the case page shows next to (or instead of) the alerts.
func RegimeNotes(f Facts) []Note {
	if !isEnforcement(f.EnforcementKind) {
		return nil
	}
	var notes []Note
	switch {
	case f.OpenedOn != nil && isCPC921(f.EnforcementKind) && f.OpenedOn.Before(Lei14195Effective):
		notes = append(notes, NoteBeforeLei14195)
	case f.OpenedOn == nil && isCPC921(f.EnforcementKind):
		notes = append(notes, NoteOpenedOnMissing)
	}
	if PrescriptionYears(f) == nil {
		notes = append(notes, NotePrescriptionYearsMissing)
	}

	return notes
}
