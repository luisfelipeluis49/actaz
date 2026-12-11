// Package crmevents holds the audit and follow-up effects the Rust app ran as
// event listeners. They run in the caller's transaction, so the effect commits
// or rolls back with the change that caused it.
package crmevents

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
)

// ContactCreated logs the new contact with its source only.
func ContactCreated(ctx context.Context, firmID int64, actor *int64, contactID int64, source string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actor, Action: "contact.created", SubjectType: "Contact", SubjectID: &contactID,
		Metadata: map[string]any{"source": source},
	})

	return err
}

// Interaction describes a logged timeline entry.
type Interaction struct {
	FirmID     int64
	Actor      *int64
	ContactID  int64
	ID         int64
	Direction  string
	CorrectsID *int64
}

// InteractionLogged logs the entry (ids and direction, never the summary) and,
// when it is the lead's inbound reply and not a correction, cancels the open
// follow-ups of the contact (ADR 0022).
func InteractionLogged(ctx context.Context, e Interaction) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &e.FirmID, UserID: e.Actor, Action: "contact.interaction_logged", SubjectType: "ContactInteraction", SubjectID: &e.ID,
		Metadata: map[string]any{"contact_id": e.ContactID, "direction": e.Direction, "corrects_interaction_id": e.CorrectsID},
	})
	if err != nil || e.Direction != "entrada" || e.CorrectsID != nil {
		return err
	}

	_, err = crmfollowups.CancelOpen(ctx, e.FirmID, crmfollowups.Scope{ContactID: e.ContactID}, crmfollowups.CancelReplied, e.Actor)

	return err
}
