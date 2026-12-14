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
	laravel.ListenAtDispatch(cancelFollowUpsOnReply),
	laravel.ListenAtDispatch(cancelFollowUpsOnWin),
	laravel.ListenAtDispatch(cancelFollowUpsOnLoss),
}

// Typed metadata, one struct per action: the JSON keys are the ones the Rust listeners write, and a field is the only
// way to add a key, so no free text reaches the log.
type (
	loginMetadata struct {
		Email string `json:"email"`
	}
	profileUpdatedMetadata struct {
		ProfileID int64 `json:"profile_id"`
	}
	contactCreatedMetadata struct {
		Source string `json:"source"`
	}
	interactionMetadata struct {
		ContactID             int64  `json:"contact_id"`
		Direction             string `json:"direction"`
		CorrectsInteractionID *int64 `json:"corrects_interaction_id"`
	}
)

// record appends one entry; every listener below reduces to it.
func record(ctx context.Context, firm, user *int64, action, subjectType string, subject *int64, metadata any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: firm, UserID: user, Action: action, SubjectType: subjectType, SubjectID: subject, Metadata: metadata,
	})

	return err
}

// LogUserLoggedIn writes `auth.login`. The email is in the metadata for parity with Rust (see #228).
func LogUserLoggedIn(ctx context.Context, e events.UserLoggedIn) error {
	return record(ctx, e.FirmID, &e.UserID, "auth.login", "User", &e.UserID, loginMetadata{e.Email})
}

// LogUserProfileUpdated writes `firm_user.profile_updated`.
func LogUserProfileUpdated(ctx context.Context, e events.UserProfileUpdated) error {
	return record(ctx, &e.FirmID, &e.ActorUserID, "firm_user.profile_updated", "User", &e.TargetUserID, profileUpdatedMetadata{e.ProfileID})
}

// LogContactCreated writes `contact.created`.
func LogContactCreated(ctx context.Context, e events.ContactCreated) error {
	return record(ctx, &e.FirmID, e.ActorUserID, "contact.created", "Contact", &e.ContactID, contactCreatedMetadata{e.Source})
}

// LogContactInteraction writes `contact.interaction_logged`.
func LogContactInteraction(ctx context.Context, e events.ContactInteractionLogged) error {
	return record(ctx, &e.FirmID, e.ActorUserID, "contact.interaction_logged", "ContactInteraction", &e.InteractionID,
		interactionMetadata{e.ContactID, e.Direction, e.CorrectsInteractionID})
}
