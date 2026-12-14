package publications

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

const deadlineSubject = "deadline"

// FlagDerivedDeadlines flags every open deadline created from the publication
// after the source cancelled it or changed its content (#91). The import only
// flags: a lawyer decides. It is system-level, with no user, so it sees every
// case of the firm; nothing here is shown to anyone. previousSHA is the hash the
// row had before the change. Returns the number of reviews opened or updated.
func FlagDerivedDeadlines(ctx context.Context, p *models.Publication, previousSHA string, cancelled bool) (int, error) {
	open, err := openDerivedDeadlines(ctx, p)
	if err != nil {
		return 0, err
	}
	kind := models.ReviewKindChanged
	if cancelled {
		kind = models.ReviewKindCancelled
	}
	for i := range open {
		if err := flag(ctx, p, &open[i], previousSHA, kind); err != nil {
			return 0, err
		}
	}

	return len(open), nil
}

// openDerivedDeadlines are the publication's deadlines still neither completed
// nor cancelled.
func openDerivedDeadlines(ctx context.Context, p *models.Publication) ([]models.Deadline, error) {
	links, err := model.Query[models.PublicationDeadline]().WhereEq("firm_id", p.FirmID).WhereEq("publication_id", p.ID).Get(ctx)
	if err != nil || len(links) == 0 {
		return nil, err
	}
	ids := make([]int64, len(links))
	for i, l := range links {
		ids[i] = l.DeadlineID
	}

	return model.Query[models.Deadline]().WhereEq("firm_id", p.FirmID).WhereIn("id", ids).
		WhereNull("completed_at").WhereNull("cancelled_at").OrderBy("id").Get(ctx)
}

// flag opens a pending review for the deadline, or updates the one already open.
// A cancellation outranks a content change; the original "before" hash is kept.
func flag(ctx context.Context, p *models.Publication, d *models.Deadline, previousSHA, kind string) error {
	pending, err := pendingReview(ctx, d.FirmID, d.ID)
	if err != nil {
		return err
	}
	if len(pending) > 0 {
		if err := updateReview(ctx, &pending[0], p, kind); err != nil {
			return err
		}

		return recordFlag(ctx, d, &pending[0], "deadline.publication_review_updated")
	}

	return openReview(ctx, p, d, previousSHA, kind)
}

func openReview(ctx context.Context, p *models.Publication, d *models.Deadline, previousSHA, kind string) error {
	review := models.PublicationReview{
		FirmID: d.FirmID, PublicationID: p.ID, DeadlineID: d.ID, Kind: kind, Status: models.PubReviewPending,
		PreviousSHA256: previousSHA, CurrentSHA256: p.ContentSHA256, FatalDeadlineBefore: d.FatalDeadline,
	}
	if err := model.Create(ctx, &review); err != nil {
		return err
	}

	return recordFlag(ctx, d, &review, "deadline.publication_review_opened")
}

func pendingReview(ctx context.Context, firmID, deadlineID int64) ([]models.PublicationReview, error) {
	return model.Query[models.PublicationReview]().WhereEq("firm_id", firmID).WhereEq("deadline_id", deadlineID).WhereEq("status", models.PubReviewPending).Limit(1).Get(ctx)
}

func updateReview(ctx context.Context, review *models.PublicationReview, p *models.Publication, kind string) error {
	if review.Kind == models.ReviewKindCancelled {
		kind = models.ReviewKindCancelled
	}

	return model.Update(ctx, review, db.Values{"kind": kind, "publication_id": p.ID, "current_sha256": p.ContentSHA256})
}

func recordFlag(ctx context.Context, d *models.Deadline, review *models.PublicationReview, action string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &d.FirmID, Action: action, SubjectType: deadlineSubject, SubjectID: &d.ID,
		Metadata: map[string]any{
			"review_id": review.ID, "publication_id": review.PublicationID, "kind": review.Kind, "fatal_deadline": d.FatalDeadline,
		},
	})

	return err
}
