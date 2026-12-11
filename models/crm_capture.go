package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// ContactConsent is one append-only LGPD consent event: a grant, or the
// revocation that points back to it through GrantID.
type ContactConsent struct {
	ID                int64                    `json:"id"`
	FirmID            int64                    `json:"firm_id"`
	ContactID         int64                    `json:"contact_id"`
	Purpose           string                   `json:"purpose"`
	Status            string                   `json:"status"`
	AuthorizedAddress *string                  `json:"-"`
	TextVersion       string                   `json:"text_version"`
	TextHash          string                   `json:"text_hash"`
	RecordedAt        time.Time                `json:"recorded_at"`
	Channel           string                   `json:"channel"`
	IPAddress         *crypt.Encrypted[string] `json:"-"`
	UserAgent         *crypt.Encrypted[string] `json:"-"`
	RecordedByID      *int64                   `json:"recorded_by_id"`
	RevokedAt         *time.Time               `json:"revoked_at"`
	GrantID           *int64                   `json:"grant_id"`
	Disposition       *string                  `json:"disposition"`
}

// ContactInteraction is an entry of a contact's timeline. The summary is
// sealed and append-only.
type ContactInteraction struct {
	ID                 int64                    `json:"id"`
	FirmID             int64                    `json:"firm_id"`
	ContactID          int64                    `json:"contact_id"`
	AuthorUserID       *int64                   `json:"author_user_id"`
	Channel            *string                  `json:"channel"`
	EntryPoint         *string                  `json:"entry_point" db:",default"`
	Kind               string                   `json:"kind"`
	Direction          string                   `json:"direction"`
	OccurredAt         time.Time                `json:"occurred_at"`
	Administrative     bool                     `json:"administrative" db:",default"`
	Summary            *crypt.Encrypted[string] `json:"-"`
	SummaryClearedByID *int64                   `json:"summary_cleared_by_id"`
	CorrectsID         *int64                   `json:"corrects_interaction_id" db:"corrects_interaction_id"`
	OpportunityID      *int64                   `json:"opportunity_id"`
}

// ChannelCaptureEntry records one capture from any of the five channels, for
// the inbox and for the idempotent replay of an external ID.
type ChannelCaptureEntry struct {
	ID                   int64            `json:"id"`
	FirmID               int64            `json:"firm_id"`
	ContactID            int64            `json:"contact_id"`
	InteractionID        *int64           `json:"interaction_id"`
	Channel              string           `json:"channel"`
	EntryPoint           *string          `json:"entry_point"`
	ExternalID           *string          `json:"external_id"`
	WhatsappThreadID     *int64           `json:"whatsapp_thread_id"`
	PortalRequirementID  *int64           `json:"portal_requirement_id"`
	Status               string           `json:"status" db:",default"`
	AssignedUserID       *int64           `json:"assigned_user_id"`
	AssignedByUserID     *int64           `json:"assigned_by_user_id"`
	AssignedAt           *time.Time       `json:"assigned_at"`
	HandledByUserID      *int64           `json:"handled_by_user_id"`
	HandledAt            *time.Time       `json:"handled_at"`
	PotentialDuplicate   bool             `json:"potential_duplicate"`
	DuplicateCandidateID db.JSON[[]int64] `json:"duplicate_candidate_ids" db:"duplicate_candidate_ids"`
	NeedsHumanReply      bool             `json:"needs_human_reply"`
	MatchedBy            *string          `json:"matched_by"`
	Revision             int64            `json:"revision" db:",default"`
	CapturedAt           time.Time        `json:"captured_at"`
	CreatedAt            time.Time        `json:"created_at"`
	UpdatedAt            time.Time        `json:"updated_at"`
}

// TableName is the real table name.
func (ChannelCaptureEntry) TableName() string { return "channel_capture_entries" }
