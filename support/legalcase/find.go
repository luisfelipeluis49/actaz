package legalcase

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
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
