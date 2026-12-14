package crmfunnel

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/db"
	"go.laravel.com/event"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// FindOpportunity loads an opportunity in firmID or returns 404.
func FindOpportunity(ctx context.Context, firmID, id int64) (models.Opportunity, error) {
	row, err := model.Query[models.Opportunity]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Opportunity{}, httperr.NotFound()
	}

	return row, err
}

// LockOpportunity locks and loads an opportunity in firmID or returns 404.
func LockOpportunity(ctx context.Context, firmID, id int64) (models.Opportunity, error) {
	row, err := model.Query[models.Opportunity]().WhereEq("firm_id", firmID).WhereEq("id", id).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Opportunity{}, httperr.NotFound()
	}

	return row, err
}

// FindStage loads a funnel stage in firmID or returns 404.
func FindStage(ctx context.Context, firmID, id int64) (models.FunnelStage, error) {
	row, err := model.Query[models.FunnelStage]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.FunnelStage{}, httperr.NotFound()
	}

	return row, err
}

// FirstOpenStage returns the firm's leftmost open stage.
func FirstOpenStage(ctx context.Context, firmID int64) (models.FunnelStage, error) {
	return model.Query[models.FunnelStage]().WhereEq("firm_id", firmID).WhereEq("kind", models.StageOpen).
		OrderBy("position").First(ctx)
}

// HasProceedingsGround reports whether a won opportunity or a linked case
// grounds keeping sensitive triage data under LGPD art. 11 II "d".
func HasProceedingsGround(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx, `SELECT EXISTS (
		SELECT 1 FROM opportunities WHERE firm_id = ? AND contact_id = ? AND status = 'won'
	) OR EXISTS (
		SELECT 1 FROM legal_cases WHERE firm_id = ? AND contact_id = ?
	)`, firmID, contactID, firmID, contactID)
}

// MoveToStage moves an opportunity to stage inside the caller's transaction,
// running conflict screening on win and converting/reverting the contact.
func MoveToStage(ctx context.Context, opp models.Opportunity, stage models.FunnelStage, actorUserID int64, lossReason *string) (*crmconflicts.Report, error) {
	if opp.StageID == stage.ID {
		return nil, nil
	}
	if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", opp.FirmID, opp.ContactID); err != nil {
		return nil, httperr.NotFound()
	}
	if stage.Kind == models.StageWon {
		blocked, err := screenOnWin(ctx, opp, actorUserID)
		if err != nil || blocked != nil {
			return blocked, err
		}
	}

	return nil, applyStageMove(ctx, opp, stage, actorUserID, lossReason)
}

func screenOnWin(ctx context.Context, opp models.Opportunity, actorUserID int64) (*crmconflicts.Report, error) {
	scr, err := crmconflicts.Screen(ctx, opp, actorUserID, true)
	if err != nil {
		return nil, err
	}
	if !scr.Report.Unresolved {
		return nil, nil
	}
	if err := crmconflicts.Log(ctx, opp, actorUserID, "opportunity.conflict_blocked", map[string]any{}); err != nil {
		return nil, err
	}

	return &scr.Report, nil
}

func applyStageMove(ctx context.Context, opp models.Opportunity, stage models.FunnelStage, actorUserID int64, lossReason *string) error {
	status := string(stage.Kind)
	if _, err := db.Exec(ctx, `UPDATE opportunities SET stage_id = ?, status = ?,
		won_at = CASE WHEN ? = 'won' THEN now() END,
		lost_at = CASE WHEN ? = 'lost' THEN now() END,
		loss_reason = ?, updated_at = now()
		WHERE firm_id = ? AND id = ?`,
		stage.ID, status, status, status, lossReason, opp.FirmID, opp.ID); err != nil {
		return err
	}
	if err := syncContactConversion(ctx, opp, status, actorUserID); err != nil {
		return err
	}

	return recordAndDispatchMove(ctx, opp, stage, status, actorUserID)
}

func syncContactConversion(ctx context.Context, opp models.Opportunity, status string, actorUserID int64) error {
	if status == "won" {
		return convertLead(ctx, opp, actorUserID)
	}
	if status == "open" && opp.Status == models.OpportunityWon {
		return revertLead(ctx, opp, actorUserID)
	}

	return nil
}

func convertLead(ctx context.Context, opp models.Opportunity, actorUserID int64) error {
	res, err := db.Exec(ctx, `UPDATE contacts SET contact_type = 'client', status = 'converted',
		legal_basis = 'lgpd_7_v', updated_at = now()
		WHERE firm_id = ? AND id = ? AND contact_type = 'lead'`, opp.FirmID, opp.ContactID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n > 0 {
		return logContactConversion(ctx, opp.FirmID, actorUserID, opp.ContactID, "contact.converted", opp.ID)
	}

	return nil
}

func revertLead(ctx context.Context, opp models.Opportunity, actorUserID int64) error {
	res, err := db.Exec(ctx, `UPDATE contacts SET contact_type = 'lead', status = 'active',
		legal_basis = 'lgpd_7_v', updated_at = now()
		WHERE firm_id = ? AND id = ? AND contact_type = 'client' AND status = 'converted'
		  AND NOT EXISTS (SELECT 1 FROM opportunities WHERE firm_id = ? AND contact_id = ? AND status = 'won')
		  AND NOT EXISTS (SELECT 1 FROM legal_cases WHERE firm_id = ? AND contact_id = ?)`,
		opp.FirmID, opp.ContactID, opp.FirmID, opp.ContactID, opp.FirmID, opp.ContactID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n > 0 {
		return logContactConversion(ctx, opp.FirmID, actorUserID, opp.ContactID, "contact.reverted_to_lead", opp.ID)
	}

	return nil
}

func logContactConversion(ctx context.Context, firmID, actorUserID, contactID int64, action string, oppID int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: action, SubjectType: "contact", SubjectID: &contactID,
		Metadata: map[string]any{"opportunity_id": oppID},
	})

	return err
}

func recordAndDispatchMove(ctx context.Context, opp models.Opportunity, stage models.FunnelStage, status string, actorUserID int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorUserID, Action: "opportunity.stage_changed",
		SubjectType: "Opportunity", SubjectID: &opp.ID,
		Metadata: map[string]any{"from_stage_id": opp.StageID, "to_stage_id": stage.ID, "reopened": opp.Status != models.OpportunityOpen && status == "open"},
	})
	if err != nil {
		return err
	}
	if err := event.Dispatch(ctx, events.OpportunityStageChanged{
		FirmID: opp.FirmID, OpportunityID: opp.ID, FromStageID: opp.StageID, ToStageID: stage.ID,
	}); err != nil {
		return err
	}

	return dispatchOutcome(ctx, opp, status, actorUserID)
}

func dispatchOutcome(ctx context.Context, opp models.Opportunity, status string, actorUserID int64) error {
	if status == "open" {
		return nil
	}
	action := "opportunity.lost"
	if status == "won" {
		action = "opportunity.won"
	}
	if _, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorUserID, Action: action,
		SubjectType: "Opportunity", SubjectID: &opp.ID, Metadata: map[string]any{},
	}); err != nil {
		return err
	}
	if status == "won" {
		return event.Dispatch(ctx, events.OpportunityWon{FirmID: opp.FirmID, OpportunityID: opp.ID})
	}

	return event.Dispatch(ctx, events.OpportunityLost{FirmID: opp.FirmID, OpportunityID: opp.ID})
}
