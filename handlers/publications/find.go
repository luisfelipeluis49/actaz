// Package publications serves the publications inbox (Jurídico > Publicações,
// #27): the list, one publication, linking it to a case by hand, dismissing it
// and deriving a deadline through the engine. Spec: docs/domain/publications.md.
package publications

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// subjectType is the audit subject of a publication.
const subjectType = "Publication"

func showPath(id int64) string { return fmt.Sprintf("/erp/juridico/publicacoes/%d", id) }

// findPublication is the firm's publication of the route, or a 404. A
// publication linked to a case the member cannot see is a 404 too.
func findPublication(r *web.Request) (models.Publication, error) {
	var none models.Publication
	id, err := r.PathInt("id")
	if err != nil {
		return none, err
	}
	row, err := model.Query[models.Publication]().Scope(tenancy.InCurrentFirm[models.Publication](r)).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return none, auth.DenyAsNotFound()
	}
	if err != nil || row.LegalCaseID == nil {
		return row, err
	}
	_, err = legalcase.FindVisible(r, *row.LegalCaseID)

	return row, err
}

// lockPublication locks the firm's publication row inside a transaction and
// re-checks case visibility against concurrent sealing.
func lockPublication(ctx context.Context, firmID, id int64) (models.Publication, error) {
	row, err := model.Query[models.Publication]().WhereEq("firm_id", firmID).WhereEq("id", id).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return row, auth.DenyAsNotFound()
	}
	if err != nil || row.LegalCaseID == nil {
		return row, err
	}
	_, err = legalcase.FindVisible(ctx, *row.LegalCaseID)

	return row, err
}

// visibleCases are the cases the member may see, by title (sealed-case allow-list, #28).
func visibleCases(ctx context.Context) ([]legalcase.CaseOption, error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return nil, err
	}

	return viewer.VisibleCases(ctx)
}

// trimmed is the text without the blanks around it.
func trimmed(text string) string { return strings.TrimSpace(text) }
