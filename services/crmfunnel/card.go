package crmfunnel

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// createCard inserts the opportunity and logs ids only: titles are text the
// firm typed and stay out of the audit log.
func createCard(ctx context.Context, card *models.Opportunity, actor *int64) error {
	if err := model.Create(ctx, card); err != nil {
		return err
	}

	return LogCreated(ctx, card, actor)
}

// LogCreated appends the opportunity creation entry with IDs only, keeping
// firm-entered titles out of activity_log.
func LogCreated(ctx context.Context, card *models.Opportunity, actor *int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &card.FirmID, UserID: actor, Action: "opportunity.created", SubjectType: "Opportunity", SubjectID: &card.ID,
		Metadata: map[string]any{
			"contact_id": card.ContactID, "stage_id": card.StageID, "responsible_member_id": card.ResponsibleMemberID,
		},
	})

	return err
}

// recordAutoAssignment stamps the lawyer's last assignment, which rotates the
// distribution, and logs it. A nil pick means nobody was assigned.
func recordAutoAssignment(ctx context.Context, firmID, cardID int64, actor *int64, pick *candidate) error {
	if pick == nil {
		return nil
	}

	if _, err := db.Exec(ctx, "UPDATE firm_user SET last_assigned_at = clock_timestamp() WHERE firm_id = ? AND id = ?", firmID, pick.ID); err != nil {
		return err
	}

	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actor, Action: "opportunity.auto_assigned", SubjectType: "Opportunity", SubjectID: &cardID,
		Metadata: map[string]any{
			"firm_user_id": pick.ID, "opportunity_id": cardID, "candidate_count": pick.Count, "score": pick.Score,
		},
	})

	return err
}
