package models

import (
	"time"

	"go.laravel.com/date"
)

// Kinds, statuses and decisions of a publication review (#91, ADR 0016).
const (
	// ReviewKindCancelled: the source cancelled the publication.
	ReviewKindCancelled = "cancelled"
	// ReviewKindChanged: the source changed the publication's content.
	ReviewKindChanged = "changed"

	PubReviewPending      = "pending"
	PubReviewKept         = "kept"
	PubReviewRecalculated = "recalculated"
	PubReviewCancelled    = "cancelled"

	DecisionKeep        = "keep"
	DecisionRecalculate = "recalculate"
	DecisionCancel      = "cancel"
)

// PublicationReview is a flagged deadline awaiting (or after) a lawyer's
// decision. At most one pending review per deadline (partial unique index); a
// further change while pending updates it.
type PublicationReview struct {
	ID                  int64      `json:"id"`
	FirmID              int64      `json:"firm_id"`
	PublicationID       int64      `json:"publication_id"`
	DeadlineID          int64      `json:"deadline_id"`
	Kind                string     `json:"kind"`
	Status              string     `json:"status" db:",default"`
	PreviousSHA256      string     `json:"previous_sha256" db:"previous_sha256"`
	CurrentSHA256       string     `json:"current_sha256" db:"current_sha256"`
	FatalDeadlineBefore date.Date  `json:"fatal_deadline_before"`
	FatalDeadlineAfter  *date.Date `json:"fatal_deadline_after"`
	TriggerDateAfter    *date.Date `json:"trigger_date_after"`
	DecisionReason      *string    `json:"decision_reason"`
	DecidedByID         *int64     `json:"decided_by_id"`
	DecidedAt           *time.Time `json:"decided_at"`
	CreatedAt           time.Time  `json:"created_at"`
	UpdatedAt           time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (PublicationReview) TableName() string { return "publication_reviews" }

// IsPending tells whether the review still waits for a decision.
func (r PublicationReview) IsPending() bool { return r.Status == PubReviewPending }
