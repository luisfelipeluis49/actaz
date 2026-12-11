// Package events holds the domain events. An event carries identifiers and short enumerated values, never personal or
// sealed data: listeners load current state themselves, in the firm's scope (AGENTS.md rule 3).
package events

// UserLoggedIn is dispatched after a successful sign-in. Email is kept because the Rust app logs it in the
// `auth.login` entry; see docs/migration/crypto-parity.md before widening it.
type UserLoggedIn struct {
	FirmID *int64
	UserID int64
	Email  string
}

// UserProfileUpdated is dispatched when an administrator changes a member's access profile.
type UserProfileUpdated struct {
	FirmID       int64
	ActorUserID  int64
	TargetUserID int64
	ProfileID    int64
}

// ContactCreated is dispatched when a contact is created; Source is the enumerated channel, e.g. `website_form`.
type ContactCreated struct {
	FirmID      int64
	ActorUserID *int64
	ContactID   int64
	Source      string
}

// ContactInteractionLogged carries internal references only. Follow-ups (#36) read a new inbound entry as a reply, so
// the activity listener runs at dispatch, inside the writer's transaction, like the Rust listener.
type ContactInteractionLogged struct {
	FirmID                int64
	ActorUserID           *int64
	ContactID             int64
	InteractionID         int64
	Direction             string
	CorrectsInteractionID *int64
	OpportunityID         *int64
}
