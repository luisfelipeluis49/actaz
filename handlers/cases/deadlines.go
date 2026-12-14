package cases

import (
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// deadlineRows are the case's deadlines, soonest fatal date first, with the
// pending publication review of each (#91). Cancelled ones stay on the case page
// with their status.
func deadlineRows(r *web.Request, row *models.LegalCase) ([]pages.DeadlineRow, error) {
	rows, err := model.Query[models.Deadline]().WhereEq("firm_id", row.FirmID).WhereEq("legal_case_id", row.ID).
		OrderBy("fatal_deadline").OrderBy("id").Get(r)
	if err != nil {
		return nil, err
	}
	reviews, err := publications.PendingByDeadline(r, row.FirmID)
	out := make([]pages.DeadlineRow, 0, len(rows))
	for _, d := range rows {
		out = append(out, toDeadlineRow(d, reviews))
	}

	return out, err
}

func toDeadlineRow(d models.Deadline, reviews map[int64]int64) pages.DeadlineRow {
	item := pages.DeadlineRow{
		ID: d.ID, Title: d.Title, Kind: d.Kind, SoftDeadline: d.SoftDeadline, FatalDeadline: d.FatalDeadline,
		CompletedAt: d.CompletedAt, CancelledAt: d.CancelledAt, PortalVisible: d.PortalVisible,
	}
	if id, ok := reviews[d.ID]; ok {
		item.PublicationReview = &id
	}

	return item
}
