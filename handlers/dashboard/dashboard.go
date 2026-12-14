// Package dashboard serves the ERP landing page.
package dashboard

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/publicationreviews"
	"github.com/luisfelipeluis49/actaz/handlers/stagnation"
	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// listed is how many of the user's pending reviews the widget lists.
const listed = 5

// Show renders Erp/Dashboard for the firm of the signed-in member.
func Show(r *web.Request) *web.Response {
	alerts, err := stagnation.Summary(r)
	if err != nil {
		return web.Fail(err)
	}
	ops, err := publicationOps(r)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.Dashboard{Firm: *tenancy.CurrentFirm(r), StagnationAlerts: alerts, PublicationOps: ops})
}

// publicationOps is the widget of publication operations: nil, so the page does
// not render it, when the member may not view cases.
func publicationOps(r *web.Request) (*pages.PublicationOps, error) {
	if auth.Authorize(r, policies.ViewReview()) != nil {
		return nil, nil
	}
	pending, err := publicationreviews.PendingRows(r)
	if err != nil {
		return nil, err
	}
	me := models.CurrentUser(r).ID
	mine := myReviews(pending, me)
	stale, err := staleForDashboard(r, me)
	if err != nil {
		return nil, err
	}

	return &pages.PublicationOps{MyPendingReviews: len(mine), MyReviews: mine[:min(len(mine), listed)], StaleTribunals: stale}, nil
}

func myReviews(pending []pages.PublicationReviewRow, me int64) []pages.PublicationReviewRow {
	mine := []pages.PublicationReviewRow{}
	for _, row := range pending {
		if row.AssigneeID != nil && *row.AssigneeID == me {
			mine = append(mine, row)
		}
	}

	return mine
}

func staleForDashboard(r *web.Request, me int64) ([]publications.StaleTribunal, error) {
	if auth.Authorize(r, policies.ViewPublications()) != nil {
		return []publications.StaleTribunal{}, nil
	}
	threshold := services.From(r).Settings.Djen.FreshnessBusinessDays

	return publications.StaleTribunalsToday(r, me, tenancy.FirmID(r), threshold)
}
