package stagnation

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

// Why the sweep resolved an open alert (stored in the activity log).
const (
	ResolvedByMovement  = "movement"
	ResolvedNotStagnant = "no_longer_stagnant"
	// ResolvedNextStage is a statutory period that moved on to its next step
	// (300 to 365 days, ...); the next step opens as a new alert, so a dismissal
	// only ever silences one step.
	ResolvedNextStage = "next_stage"
)

// activeStatus is the only status the firm threshold and Art. 485 look at.
const activeStatus = "active"

// sweptStatuses are the case statuses the sweep looks at. Enforcement periods
// keep running while a case is suspended or archived.
var sweptStatuses = []string{"active", "suspended", "archived"}

type key struct {
	caseID int64
	kind   string
}

// wanted is an alert a case should have today.
type wanted struct {
	stage       *string
	referenceOn date.Date
	days        int
	threshold   int
	legalDate   *date.Date
}

func thresholdWanted(last date.Date, days int, threshold int32) wanted {
	return wanted{referenceOn: last, days: days, threshold: int(threshold)}
}

func statutoryWanted(a stallperiods.Alert) wanted {
	stage, legal := a.Stage, a.LegalDate

	return wanted{stage: &stage, referenceOn: a.ReferenceOn, days: a.Days, threshold: a.Threshold, legalDate: &legal}
}

// sameAlert reports whether the open alert still stands: same stage, counted
// from the same date. A firm-threshold alert stands until the case moves (its
// stored movement date is not refreshed).
func (w wanted) sameAlert(alert models.StagnationAlert) bool {
	if !sameString(alert.Stage, w.stage) {
		return false
	}
	if alert.Kind == models.KindThreshold {
		return !w.referenceOn.After(alert.LastMovementOn)
	}

	return w.referenceOn == alert.LastMovementOn
}

func sameString(a, b *string) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}

func sameDate(a, b *date.Date) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}

func sameID(a, b *int64) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}

// FactsOf are the case facts the statutory rules read (dates and enums only,
// never sealed text).
func FactsOf(c models.LegalCase) stallperiods.Facts {
	return stallperiods.Facts{
		Status: c.Status, Judicial: c.IsJudicial(), Phase: deref(c.Phase), EnforcementKind: deref(c.EnforcementKind),
		OpenedOn: c.OpenedOn, UnsuccessfulAttemptKnownOn: c.UnsuccessfulAttemptKnownOn,
		PrescriptionYears: intOf(c.PrescriptionYears), PlaintiffPendingSince: c.PlaintiffPendingSince,
	}
}

func deref(s *string) string {
	if s == nil {
		return ""
	}

	return *s
}

func intOf(v *int32) *int {
	if v == nil {
		return nil
	}
	n := int(*v)

	return &n
}

// assess is the firm-threshold alert of an active case that went at least its
// threshold in days without movement.
func assess(c models.LegalCase, last *date.Date, t Thresholds, today date.Date) *wanted {
	threshold := t.ForArea(c.PracticeArea)
	if c.Status != activeStatus || threshold == nil || last == nil {
		return nil
	}
	days := stallperiods.DaysBetween(*last, today)
	if days < int(*threshold) {
		return nil
	}
	w := thresholdWanted(*last, days, *threshold)

	return &w
}

// countsMovement reports whether movement of the case ends alerts of this
// kind. The enforcement periods run from a fixed milestone and movement does
// not stop them; Art. 485 III ends when the lawyer clears the pending act.
func countsMovement(kind string) bool {
	return kind == models.KindThreshold || kind == stallperiods.KindStalledYear
}
