// Package publicationreviews serves the reviews of deadlines whose source
// publication was cancelled or changed (#91, ADR 0016). The import only flags;
// a lawyer with `law.cases.manage` keeps, recalculates or cancels each one.
// Spec: docs/domain/publication-reviews.md.
package publicationreviews

import (
	"database/sql"
	"errors"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

func showPath(id int64) string { return fmt.Sprintf("/erp/juridico/prazos/revisoes-publicacao/%d", id) }

// find is the review of the route if its case is visible, else a 404.
func find(r *web.Request) (models.PublicationReview, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.PublicationReview{}, err
	}
	review, err := publications.FindReview(r, id)
	if errors.Is(err, sql.ErrNoRows) {
		return review, auth.DenyAsNotFound()
	}

	return review, err
}

// viewable is find plus the view permission.
func viewable(r *web.Request) (models.PublicationReview, error) {
	review, err := find(r)
	if err != nil {
		return review, err
	}

	return review, auth.Authorize(r, policies.ViewReview())
}

func deadlineOf(r *web.Request, review models.PublicationReview) (models.Deadline, error) {
	return model.Query[models.Deadline]().WhereEq("id", review.DeadlineID).WhereEq("firm_id", review.FirmID).First(r)
}
