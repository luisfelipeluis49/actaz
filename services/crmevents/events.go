// Package crmevents dispatches CRM domain events so their audit and follow-up
// effects run in the caller's transaction and can be faked in tests.
package crmevents

import (
	"context"

	"go.laravel.com/event"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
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

// InteractionLogged dispatches events.ContactInteractionLogged at dispatch,
// logging the entry and cancelling open follow-ups on an inbound reply.
func InteractionLogged(ctx context.Context, e Interaction) error {
	return event.Dispatch(ctx, events.ContactInteractionLogged{
		FirmID: e.FirmID, ActorUserID: e.Actor, ContactID: e.ContactID,
		InteractionID: e.ID, Direction: e.Direction, CorrectsInteractionID: e.CorrectsID,
	})
}
