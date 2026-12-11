// Package crmfollowups creates, sweeps and cancels the follow-up reminders of
// a lead (ADR 0024, CRM rule 7).
package crmfollowups

import (
	"context"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/crmdates"
)

// SubjectType is the activity-log subject of a follow-up.
const SubjectType = "FollowUp"

const insertSQL = `INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on, responsible_member_id)
	SELECT ?, id, contact_id, ?, ?, responsible_member_id FROM opportunities
	WHERE firm_id = ? AND id = ? AND contact_id = ?
	RETURNING id`

// ScheduleForIntake creates the three follow-ups of an intake opportunity in
// the intake transaction.
func ScheduleForIntake(ctx context.Context, firmID, opportunityID, contactID int64, requestedOn time.Time, actor *int64) error {
	for i, due := range crmdates.FollowUpDates(requestedOn) {
		sequence := i + 1

		id, err := db.SelectOne[int64](ctx, insertSQL, firmID, sequence, due, firmID, opportunityID, contactID)
		if err != nil {
			return err
		}

		if err := logCreated(ctx, firmID, id, actor, map[string]any{
			"opportunity_id": opportunityID, "contact_id": contactID, "sequence": sequence,
		}); err != nil {
			return err
		}
	}

	return nil
}

func logCreated(ctx context.Context, firmID, id int64, actor *int64, metadata map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actor, Action: "follow_up.created", SubjectType: SubjectType, SubjectID: &id, Metadata: metadata,
	})

	return err
}
