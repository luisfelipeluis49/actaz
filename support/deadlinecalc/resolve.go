package deadlinecalc

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// FindReview is the firm's review with this id, or sql.ErrNoRows so other
// firms' reviews are never revealed.
func FindReview(ctx context.Context, firmID, id int64) (models.DeadlineReview, error) {
	return model.Query[models.DeadlineReview]().WhereEq("id", id).WhereEq("firm_id", firmID).First(ctx)
}

// PendingReviews are the firm's open proposals, soonest fatal date first.
func PendingReviews(ctx context.Context, firmID int64) ([]models.DeadlineReview, error) {
	return model.Query[models.DeadlineReview]().WhereEq("firm_id", firmID).WhereEq("status", models.ReviewPending).
		OrderBy("proposed_fatal_deadline").OrderBy("id").Get(ctx)
}

// Accept applies the proposal to the deadline, with the new trail, and logs it.
func Accept(ctx context.Context, review *models.DeadlineReview, actorID int64) error {
	d, err := model.Query[models.Deadline]().WhereEq("id", review.DeadlineID).WhereEq("firm_id", review.FirmID).First(ctx)
	if err != nil {
		return err
	}
	if err := checkOpen(d); err != nil {
		return err
	}
	previous := d.FatalDeadline
	if err := model.Update(ctx, &d, acceptedValues(review, d)); err != nil {
		return err
	}
	if err := resolve(ctx, review, models.ReviewAccepted, actorID); err != nil {
		return err
	}

	return logAccepted(ctx, &d, review.ID, previous, actorID)
}

func logAccepted(ctx context.Context, d *models.Deadline, reviewID int64, previous date.Date, actorID int64) error {
	return logDeadline(ctx, d, &actorID, "deadline.recalculation_accepted", map[string]any{
		"review_id": reviewID, "previous_fatal_deadline": previous, "fatal_deadline": d.FatalDeadline,
		"soft_deadline": d.SoftDeadline,
	})
}

func checkOpen(d models.Deadline) error {
	if d.CompletedAt != nil {
		return invalid("review", "O prazo já foi cumprido; descarte a revisão.")
	}
	if d.CancelledAt != nil {
		return invalid("review", "O prazo foi cancelado; descarte a revisão.")
	}

	return nil
}

func acceptedValues(review *models.DeadlineReview, d models.Deadline) db.Values {
	publication := review.ProposedPublicationDate
	if publication == nil {
		publication = d.PublicationDate
	}

	return db.Values{
		"fatal_deadline": review.ProposedFatalDeadline, "soft_deadline": review.ProposedSoftDeadline,
		"publication_date": publication, "calculation": review.ProposedCalculation,
	}
}

// Dismiss keeps the stored dates and logs the decision.
func Dismiss(ctx context.Context, review *models.DeadlineReview, actorID int64) error {
	if err := resolve(ctx, review, models.ReviewDismissed, actorID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &review.FirmID, UserID: &actorID, Action: "deadline.recalculation_dismissed", SubjectType: "deadline",
		SubjectID: &review.DeadlineID, Metadata: map[string]any{
			"review_id": review.ID, "fatal_deadline": review.PreviousFatalDeadline,
			"proposed_fatal_deadline": review.ProposedFatalDeadline,
		},
	})

	return err
}

func resolve(ctx context.Context, review *models.DeadlineReview, status string, actorID int64) error {
	return model.Update(ctx, review, db.Values{"status": status, "resolved_by_id": actorID, "resolved_at": time.Now().UTC()})
}

// DeadlineOf is the deadline a review proposes a date for; false when it is gone.
func DeadlineOf(ctx context.Context, review models.DeadlineReview) (models.Deadline, bool, error) {
	d, err := model.Query[models.Deadline]().WhereEq("id", review.DeadlineID).WhereEq("firm_id", review.FirmID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return d, false, nil
	}

	return d, err == nil, err
}
