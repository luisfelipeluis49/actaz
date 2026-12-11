// Package activitylog turns domain events into append-only `activity_log` rows, as src/listeners/mod.rs does.
package activitylog

import (
	"context"

	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
)

// All lists the listeners; bootstrap.Options registers them.
var All = []laravel.Listener{
	laravel.Listen(LogUserLoggedIn),
	laravel.Listen(LogUserProfileUpdated),
	laravel.Listen(LogContactCreated),
	// At dispatch, so the entry commits or rolls back with the interaction, as `#[listener(at_dispatch)]` in Rust.
	laravel.ListenAtDispatch(LogContactInteraction),
}

// LogUserLoggedIn writes `auth.login`. The email is in the metadata for parity with Rust.
func LogUserLoggedIn(ctx context.Context, e events.UserLoggedIn) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: e.FirmID, UserID: &e.UserID, Action: "auth.login", SubjectType: "User", SubjectID: &e.UserID,
		Metadata: map[string]any{"email": e.Email},
	})

	return err
}

// LogUserProfileUpdated writes `firm_user.profile_updated`.
func LogUserProfileUpdated(ctx context.Context, e events.UserProfileUpdated) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &e.FirmID, UserID: &e.ActorUserID, Action: "firm_user.profile_updated", SubjectType: "User",
		SubjectID: &e.TargetUserID, Metadata: map[string]any{"profile_id": e.ProfileID},
	})

	return err
}

// LogContactCreated writes `contact.created`.
func LogContactCreated(ctx context.Context, e events.ContactCreated) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &e.FirmID, UserID: e.ActorUserID, Action: "contact.created", SubjectType: "Contact",
		SubjectID: &e.ContactID, Metadata: map[string]any{"source": e.Source},
	})

	return err
}

// LogContactInteraction writes `contact.interaction_logged`.
func LogContactInteraction(ctx context.Context, e events.ContactInteractionLogged) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &e.FirmID, UserID: e.ActorUserID, Action: "contact.interaction_logged", SubjectType: "ContactInteraction",
		SubjectID: &e.InteractionID,
		Metadata: map[string]any{
			"contact_id": e.ContactID, "direction": e.Direction, "corrects_interaction_id": e.CorrectsInteractionID,
		},
	})

	return err
}
