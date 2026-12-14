package legalcase

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// FindVisible loads the case when the member may see it, otherwise a 404
// denial: also for another firm's case and for a missing ID, so a response never
// reveals that a sealed case exists.
func FindVisible(ctx context.Context, caseID int64) (*models.LegalCase, error) {
	viewer, err := RequireViewer(ctx)
	if err != nil {
		return nil, auth.DenyAsNotFound()
	}
	visible, args := viewer.VisibleCaseIDs(ctx)
	found, err := model.Query[models.LegalCase]().WhereEq("id", caseID).WhereRaw("id IN ("+visible+")", args...).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, auth.DenyAsNotFound()
	}
	if err != nil {
		return nil, err
	}

	return &found, nil
}

// CanView reports whether the member may see an already loaded case: a normal
// unsealed case is open to the firm, anything else asks the database with the
// same rule as FindVisible, so strict secrecy applies here too.
func (v Viewer) CanView(ctx context.Context, c *models.LegalCase) (bool, error) {
	if !c.IsSealed && c.ConfidentialityLevel == models.LevelNormal {
		return c.FirmID == v.FirmID, nil
	}

	return v.CanViewCase(ctx, c.ID)
}

// CanViewID reports whether userID in firmID may see caseID (true when nil).
func CanViewID(ctx context.Context, userID, firmID int64, caseID *int64) (bool, error) {
	if caseID == nil {
		return true, nil
	}
	viewer, err := ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return false, err
	}

	return viewer.CanViewCase(ctx, *caseID)
}

// FindByCNJ looks up a firm case by its canonical CNJ string (matching either
// plain or blinded sealed numbers).
func FindByCNJ(ctx context.Context, firmID int64, formatted string) (*models.LegalCase, error) {
	index, err := sealed.IndexOf(ctx, sealed.LabelCNJ, firmID, formatted)
	if err != nil {
		return nil, err
	}
	found, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).
		WhereRaw("(case_number = ? OR case_number_index = ?)", formatted, index).OrderBy("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

// IsMember reports whether the user is on the case's allow-list.
func IsMember(ctx context.Context, caseID, userID int64) (bool, error) {
	rows, err := db.Select[idRow](ctx, "SELECT id FROM case_members WHERE legal_case_id = ? AND user_id = ? LIMIT 1", caseID, userID)

	return len(rows) > 0, err
}

// AddMember puts the user on the case's allow-list; adding a member twice is a
// no-op.
func AddMember(ctx context.Context, firmID, caseID, userID int64, addedBy *int64) error {
	member, err := IsMember(ctx, caseID, userID)
	if err != nil || member {
		return err
	}

	return model.Create(ctx, &models.CaseMember{FirmID: firmID, LegalCaseID: caseID, UserID: userID, AddedByID: addedBy})
}

// Members lists the allow-list of a case, oldest first.
func Members(ctx context.Context, caseID int64) ([]models.CaseMember, error) {
	return model.Query[models.CaseMember]().WhereEq("legal_case_id", caseID).OrderBy("id").Get(ctx)
}
