package pages

import (
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// PublicationReviewRow is a pending review as listed on the Prazos page.
type PublicationReviewRow struct {
	ID            int64     `json:"id"`
	Kind          string    `json:"kind"`
	DeadlineID    int64     `json:"deadline_id"`
	DeadlineTitle string    `json:"deadline_title"`
	CaseLabel     string    `json:"case_label"`
	FatalDeadline date.Date `json:"fatal_deadline"`
	AssigneeID    *int64    `json:"assignee_id"`
	PublicationID int64     `json:"publication_id"`
	Tribunal      string    `json:"tribunal"`
	FlaggedAt     time.Time `json:"flagged_at"`
}

// ReviewView is the review on its page.
type ReviewView struct {
	ID                  int64      `json:"id"`
	Kind                string     `json:"kind"`
	Status              string     `json:"status"`
	FatalDeadlineBefore date.Date  `json:"fatal_deadline_before"`
	FatalDeadlineAfter  *date.Date `json:"fatal_deadline_after"`
	TriggerDateAfter    *date.Date `json:"trigger_date_after"`
	DecisionReason      *string    `json:"decision_reason"`
	DecidedByName       *string    `json:"decided_by_name"`
	DecidedAt           *time.Time `json:"decided_at"`
	FlaggedAt           time.Time  `json:"flagged_at"`
}

// ReviewDeadline is the flagged deadline on the review page.
type ReviewDeadline struct {
	ID             int64                  `json:"id"`
	Title          string                 `json:"title"`
	Kind           string                 `json:"kind"`
	TriggerKind    *deadlines.TriggerKind `json:"trigger_kind"`
	TriggerDate    *date.Date             `json:"trigger_date"`
	Length         *int                   `json:"length"`
	Unit           *deadlines.LengthUnit  `json:"unit"`
	SoftDeadline   date.Date              `json:"soft_deadline"`
	FatalDeadline  date.Date              `json:"fatal_deadline"`
	AssigneeName   *string                `json:"assignee_name"`
	IsOpen         bool                   `json:"is_open"`
	Completed      bool                   `json:"completed"`
	Cancelled      bool                   `json:"cancelled"`
	CanRecalculate bool                   `json:"can_recalculate"`
	Calculation    *deadlines.Calculation `json:"calculation"`
}

// ReviewPublication is the publication's current state on the review page.
type ReviewPublication struct {
	ID                 int64      `json:"id"`
	Tribunal           string     `json:"tribunal"`
	AvailabilityDate   date.Date  `json:"availability_date"`
	PublicationDate    *date.Date `json:"publication_date"`
	Cancelled          bool       `json:"cancelled"`
	CancelledOn        *date.Date `json:"cancelled_on"`
	CancellationReason *string    `json:"cancellation_reason"`
}

// ReviewCase is the case on the review page.
type ReviewCase struct {
	ID         int64   `json:"id"`
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
}

// ReviewTask is an open task of the case. Tasks have no link to publications or
// deadlines, so they are listed for the lawyer to check by hand; none is
// changed automatically.
type ReviewTask struct {
	ID     int64      `json:"id"`
	Title  string     `json:"title"`
	Status string     `json:"status"`
	DueOn  *date.Date `json:"due_on"`
}

// PublicationReviewShow is the props of `Erp/Law/PublicationReviews/Show`.
type PublicationReviewShow struct {
	Firm                 models.Firm              `json:"firm"`
	Review               ReviewView               `json:"review"`
	Deadline             ReviewDeadline           `json:"deadline"`
	Publication          ReviewPublication        `json:"publication"`
	LegalCase            ReviewCase               `json:"legal_case"`
	Tasks                []ReviewTask             `json:"tasks"`
	SuggestedTriggerDate *date.Date               `json:"suggested_trigger_date"`
	Correction           *publications.Correction `json:"correction"`
	CanDecide            bool                     `json:"can_decide"`
}

// Component is the page file under resources/js/pages.
func (PublicationReviewShow) Component() string { return "Erp/Law/PublicationReviews/Show" }
