package publicationreviews

import (
	"context"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// PendingRows are the pending reviews the viewer may see (sealed cases, #28), as
// listed on the Prazos page and counted on the dashboard. Case labels are read
// through the case text.
func PendingRows(ctx context.Context) ([]pages.PublicationReviewRow, error) {
	reviews, err := publications.PendingReviews(ctx)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.PublicationReviewRow, 0, len(reviews))
	for _, rv := range reviews {
		row, ok, err := rowOf(ctx, rv)
		if err != nil {
			return nil, err
		}
		if ok {
			rows = append(rows, row)
		}
	}

	return rows, nil
}

func rowOf(ctx context.Context, rv models.PublicationReview) (pages.PublicationReviewRow, bool, error) {
	d, err := model.Query[models.Deadline]().WhereEq("id", rv.DeadlineID).WhereEq("firm_id", rv.FirmID).First(ctx)
	if err != nil {
		return pages.PublicationReviewRow{}, false, err
	}
	kase, err := legalcase.FindVisible(ctx, d.LegalCaseID)
	if err != nil {
		return pages.PublicationReviewRow{}, false, nil //nolint:nilerr // a case the viewer cannot see is left out
	}
	tribunal, err := tribunalOf(ctx, rv)

	return pages.PublicationReviewRow{
		ID: rv.ID, Kind: rv.Kind, DeadlineID: d.ID, DeadlineTitle: d.Title, CaseLabel: caseLabel(kase), FatalDeadline: d.FatalDeadline,
		AssigneeID: d.AssigneeID, PublicationID: rv.PublicationID, Tribunal: tribunal, FlaggedAt: rv.UpdatedAt,
	}, true, err
}

func caseLabel(kase *models.LegalCase) string {
	text := legalcase.TextOf(kase)
	if text.CaseNumber != nil {
		return *text.CaseNumber
	}

	return text.Title
}

func tribunalOf(ctx context.Context, rv models.PublicationReview) (string, error) {
	rows, err := model.Query[models.Publication]().WhereEq("id", rv.PublicationID).WhereEq("firm_id", rv.FirmID).Limit(1).Get(ctx)
	if err != nil || len(rows) == 0 {
		return "", err
	}

	return rows[0].Tribunal, nil
}
