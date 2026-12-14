package activitylog

import (
	"context"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
)

func cancelFollowUpsOnReply(ctx context.Context, e events.ContactInteractionLogged) error {
	if e.Direction != "entrada" || e.CorrectsInteractionID != nil {
		return nil
	}
	_, err := crmfollowups.CancelOpen(ctx, e.FirmID, crmfollowups.Scope{ContactID: e.ContactID}, crmfollowups.CancelReplied, e.ActorUserID)

	return err
}

func cancelFollowUpsOnWin(ctx context.Context, e events.OpportunityWon) error {
	_, err := crmfollowups.CancelOpen(ctx, e.FirmID, crmfollowups.Scope{OpportunityID: e.OpportunityID}, crmfollowups.CancelWon, nil)

	return err
}

func cancelFollowUpsOnLoss(ctx context.Context, e events.OpportunityLost) error {
	_, err := crmfollowups.CancelOpen(ctx, e.FirmID, crmfollowups.Scope{OpportunityID: e.OpportunityID}, crmfollowups.CancelLost, nil)

	return err
}
