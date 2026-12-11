package stallperiods

import (
	"slices"
	"strconv"

	"go.laravel.com/date"
)

// enforcementStatuses are the statuses in which suspension and prescription keep running: the court archives the
// case after the year of suspension and prescription runs while it is archived. Only closed stops them.
var enforcementStatuses = []string{"active", "suspended", "archived"}

// Alerts is every statutory alert the case should have on today, each at its
// latest reached stage. lastMovement is the #31 movement date.
func Alerts(f Facts, lastMovement *date.Date, today date.Date) []Alert {
	if !f.Judicial {
		return nil
	}
	var alerts []Alert
	alerts = appendIf(alerts, stalledYear(f, lastMovement, today))
	alerts = appendIf(alerts, abandonment(f, today))

	return append(alerts, enforcementAlerts(f, today)...)
}

func appendIf(alerts []Alert, alert *Alert) []Alert {
	if alert == nil {
		return alerts
	}

	return append(alerts, *alert)
}

// counted is the latest threshold reached by days, as an alert counted from since.
func counted(kind string, since, today date.Date, steps []int, legal date.Date) *Alert {
	days := DaysBetween(since, today)
	for i := len(steps) - 1; i >= 0; i-- {
		if days >= steps[i] {
			return &Alert{Kind: kind, Stage: strconv.Itoa(steps[i]), ReferenceOn: since, Days: days, Threshold: steps[i], LegalDate: legal}
		}
	}

	return nil
}

// stalledYear is CPC Art. 485 II: knowledge phase, active, no movement for 300 / 365 days.
func stalledYear(f Facts, last *date.Date, today date.Date) *Alert {
	if f.Status != "active" || f.Phase != "knowledge" || last == nil {
		return nil
	}

	return counted(KindStalledYear, *last, today, StalledYearDays, AddYears(*last, 1))
}

// abandonment is CPC Art. 485 III: an act pending on the plaintiff for 20 / 30 days. It counts from the date the
// lawyer enters; Art. 485 §1º also requires personal intimation (a legal review item).
func abandonment(f Facts, today date.Date) *Alert {
	if f.Status != "active" || f.PlaintiffPendingSince == nil {
		return nil
	}
	since := *f.PlaintiffPendingSince

	return counted(KindAbandonment, since, today, AbandonmentDays, AddDays(since, 30))
}

// enforcementAlerts are CPC Art. 921 and Lei 6.830/1980 Art. 40.
func enforcementAlerts(f Facts, today date.Date) []Alert {
	dates := EnforcementDates(f)
	if dates == nil || !slices.Contains(enforcementStatuses, f.Status) || slices.Contains(RegimeNotes(f), NoteBeforeLei14195) {
		return nil
	}
	var alerts []Alert
	alerts = appendIf(alerts, suspension(*dates, today))

	return appendIf(alerts, prescription(*dates, today))
}

func suspension(d Dates, today date.Date) *Alert {
	stage, fires := "", d.SuspensionWarning
	switch {
	case !today.Before(d.SuspensionEnd):
		stage, fires = StageSuspensionEnd, d.SuspensionEnd
	case !today.Before(d.SuspensionWarning):
		stage = StageSuspensionWarning
	default:
		return nil
	}

	return milestoneAlert(KindSuspension, stage, d, fires, d.SuspensionEnd, today)
}

func prescription(d Dates, today date.Date) *Alert {
	if d.Prescription == nil {
		return nil
	}
	stage, fires, ok := prescriptionStage(*d.Prescription, today)
	if !ok {
		return nil
	}

	return milestoneAlert(KindPrescription, stage, d, fires, *d.Prescription, today)
}

// prescriptionStage is "reached" on the date itself, otherwise the closest warning already fired.
func prescriptionStage(prescription, today date.Date) (string, date.Date, bool) {
	if !today.Before(prescription) {
		return StagePrescription, prescription, true
	}
	for i := len(PrescriptionWarningDays) - 1; i >= 0; i-- {
		fires := AddDays(prescription, -PrescriptionWarningDays[i])
		if !today.Before(fires) {
			return strconv.Itoa(PrescriptionWarningDays[i]), fires, true
		}
	}

	return "", date.Date{}, false
}

func milestoneAlert(kind, stage string, d Dates, fires, legal, today date.Date) *Alert {
	return &Alert{
		Kind: kind, Stage: stage, ReferenceOn: d.Milestone, Days: DaysBetween(d.Milestone, today),
		Threshold: DaysBetween(d.Milestone, fires), LegalDate: legal,
	}
}
