package publicationreviews

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// PreviewQuery is the trigger date being confirmed.
type PreviewQuery struct {
	TriggerDate *date.Date `json:"trigger_date"`
}

// Preview is the engine's new dates for a recalculation. Read-only.
func Preview(r *web.Request) *web.Response {
	review, err := previewable(r)
	if err != nil {
		return web.Fail(err)
	}
	q, err := r.Query[PreviewQuery]()
	if err != nil {
		return web.Fail(err)
	}
	if q.TriggerDate == nil {
		return web.JSON(map[string]any{"ready": false})
	}
	body, err := previewCalculation(r, review, *q.TriggerDate)
	if err != nil {
		return web.Fail(err)
	}

	return web.JSON(body)
}

func previewable(r *web.Request) (models.PublicationReview, error) {
	if err := auth.Authorize(r, policies.ManageReview()); err != nil {
		return models.PublicationReview{}, err
	}
	review, err := find(r)
	if err != nil {
		return review, err
	}

	return review, auth.Authorize(r, policies.DecideReview(&review))
}

func previewCalculation(r *web.Request, review models.PublicationReview, trigger date.Date) (map[string]any, error) {
	d, err := deadlineOf(r, review)
	if err != nil {
		return nil, err
	}

	return publications.PreviewRecalculation(r, &d, trigger)
}
