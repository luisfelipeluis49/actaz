package models

import (
	"time"

	"go.laravel.com/date"
)

// Stagnation alert statuses.
const (
	AlertOpen      = "open"
	AlertDismissed = "dismissed"
	AlertResolved  = "resolved"
)

// StagnationActivityPrefix starts every activity-log action of the stagnation
// module. Those rows never count as movement of a case, or an alert would
// resolve itself the day after it opened.
const StagnationActivityPrefix = "stagnation_alert."

// StagnationAlertSubject and StagnationRuleSubject are the activity subject types.
const (
	StagnationAlertSubject = "StagnationAlert"
	StagnationRuleSubject  = "StagnationRule"
)

// KindThreshold is the firm's own threshold alert (#31); statutory kinds (#106)
// live in support/stallperiods.
const KindThreshold = "threshold"

// StagnationAlert is an active case with no movement for at least its
// threshold (#31), or a statutory stall period (#106). The daily sweep opens
// and resolves it; a lawyer dismisses it. At most one open row per case and
// kind. An alert never changes the case or its deadlines.
type StagnationAlert struct {
	ID                  int64      `json:"id"`
	FirmID              int64      `json:"firm_id"`
	LegalCaseID         int64      `json:"legal_case_id"`
	ResponsibleUserID   *int64     `json:"responsible_user_id"`
	LastMovementOn      date.Date  `json:"last_movement_on"`
	DaysWithoutMovement int32      `json:"days_without_movement"`
	ThresholdDays       int32      `json:"threshold_days"`
	Status              string     `json:"status" db:",default"`
	DismissedByID       *int64     `json:"dismissed_by_id"`
	DismissedReason     *string    `json:"dismissed_reason"`
	DismissedUntil      *date.Date `json:"dismissed_until"`
	DismissedAt         *time.Time `json:"dismissed_at"`
	ResolvedAt          *time.Time `json:"resolved_at"`
	Kind                string     `json:"kind" db:",default"`
	Stage               *string    `json:"stage"`
	LegalDate           *date.Date `json:"legal_date"`
	CreatedAt           time.Time  `json:"created_at"`
	UpdatedAt           time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (StagnationAlert) TableName() string { return "stagnation_alerts" }

// IsOpen reports whether the alert is still open.
func (a StagnationAlert) IsOpen() bool { return a.Status == AlertOpen }

// Suppresses reports whether this dismissed alert still keeps a new one from
// opening: no movement since it was dismissed and its snooze has not ended.
func (a StagnationAlert) Suppresses(lastMovementOn, today date.Date) bool {
	if a.Status != AlertDismissed || lastMovementOn.After(a.LastMovementOn) {
		return false
	}

	return a.DismissedUntil == nil || today.Before(*a.DismissedUntil)
}

// SuppressesStage is Suppresses for an alert of the same kind at stage (#106):
// a dismissal silences only its own stage, so the next step of a statutory
// period alerts again.
func (a StagnationAlert) SuppressesStage(stage *string, referenceOn, today date.Date) bool {
	same := (a.Stage == nil && stage == nil) || (a.Stage != nil && stage != nil && *a.Stage == *stage)

	return same && a.Suppresses(referenceOn, today)
}

// StagnationRule is how many days without movement make an active case
// "parado" (#31). A nil practice area is the firm default; a slug overrides it
// for that area. No rule at all means no alerts.
type StagnationRule struct {
	ID           int64     `json:"id"`
	FirmID       int64     `json:"firm_id"`
	PracticeArea *string   `json:"practice_area"`
	Days         int32     `json:"days"`
	CreatedAt    time.Time `json:"created_at"`
	UpdatedAt    time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (StagnationRule) TableName() string { return "stagnation_rules" }
