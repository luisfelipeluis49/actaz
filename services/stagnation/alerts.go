package stagnation

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// OpenedMeta is logged when an alert opens: ids, kinds, dates and numbers
// only, because the sweep sees sealed cases too (#28).
type OpenedMeta struct {
	LegalCaseID         int64      `json:"legal_case_id"`
	Kind                string     `json:"kind"`
	Stage               *string    `json:"stage"`
	LastMovementOn      date.Date  `json:"last_movement_on"`
	DaysWithoutMovement int32      `json:"days_without_movement"`
	ThresholdDays       int32      `json:"threshold_days"`
	LegalDate           *date.Date `json:"legal_date"`
}

// ResolvedMeta is logged when the sweep resolves an alert.
type ResolvedMeta struct {
	LegalCaseID int64  `json:"legal_case_id"`
	Kind        string `json:"kind"`
	Reason      string `json:"reason"`
}

func open(ctx context.Context, c models.LegalCase, kind string, want wanted) error {
	alert := models.StagnationAlert{
		FirmID: c.FirmID, LegalCaseID: c.ID, ResponsibleUserID: c.ResponsibleUserID, LastMovementOn: want.referenceOn,
		DaysWithoutMovement: int32(want.days), ThresholdDays: int32(want.threshold), //nolint:gosec // day counts are far below int32.
		Status: models.AlertOpen, Kind: kind, Stage: want.stage, LegalDate: want.legalDate,
	}
	if err := model.Create(ctx, &alert); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &alert.FirmID, Action: "stagnation_alert.opened", SubjectType: models.StagnationAlertSubject, SubjectID: &alert.ID,
		Metadata: OpenedMeta{
			LegalCaseID: alert.LegalCaseID, Kind: kind, Stage: alert.Stage, LastMovementOn: alert.LastMovementOn,
			DaysWithoutMovement: alert.DaysWithoutMovement, ThresholdDays: alert.ThresholdDays, LegalDate: alert.LegalDate,
		},
	})

	return err
}

func resolve(ctx context.Context, alert models.StagnationAlert, reason string, now time.Time) error {
	err := model.Update(ctx, &alert, map[string]any{"status": models.AlertResolved, "resolved_at": now})
	if err != nil {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &alert.FirmID, Action: "stagnation_alert.resolved", SubjectType: models.StagnationAlertSubject, SubjectID: &alert.ID,
		Metadata: ResolvedMeta{LegalCaseID: alert.LegalCaseID, Kind: alert.Kind, Reason: reason},
	})

	return err
}
