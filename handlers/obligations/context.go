package obligations

import (
	"context"
	"database/sql"
	"errors"
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

func rowsWithContext(ctx context.Context, userID, firmID int64, canManage bool, today date.Date, views []svc.ObligationView) ([]pages.ObligationRow, error) {
	names, err := memberNamesMap(ctx, firmID)
	if err != nil {
		return nil, err
	}
	cases, err := visibleCaseTitlesMap(ctx, userID, firmID)
	if err != nil {
		return nil, err
	}
	out := make([]pages.ObligationRow, 0, len(views))
	for _, v := range views {
		out = append(out, buildObligationRow(v, userID, canManage, today, names, cases))
	}
	sortObligationRows(out)

	return out, nil
}

func buildObligationRow(v svc.ObligationView, userID int64, canManage bool, today date.Date, names, cases map[int64]string) pages.ObligationRow {
	daysUntil := svc.DaysBetween(today, v.DueOn)
	canAct := canManage || (v.ResponsibleUserID != nil && *v.ResponsibleUserID == userID)

	return pages.ObligationRow{
		ObligationView: v, DaysUntil: daysUntil, Group: urgencyGroup(v, daysUntil),
		CaseLabel: lookupLabel(v.LegalCaseID, cases), ResponsibleName: lookupLabel(v.ResponsibleUserID, names),
		CanAct: canAct && v.IsOpen(), CanReassign: canManage && v.IsOpen(),
	}
}

func urgencyGroup(v svc.ObligationView, daysUntil int64) string {
	if !v.IsOpen() {
		return "closed"
	}
	if daysUntil < 0 {
		return "overdue"
	}
	if daysUntil <= 7 {
		return "week"
	}
	if daysUntil <= 30 {
		return "thirty"
	}

	return "later"
}

func sortObligationRows(rows []pages.ObligationRow) {
	slices.SortFunc(rows, func(a, b pages.ObligationRow) int {
		if (a.Group == "closed") != (b.Group == "closed") {
			if a.Group == "closed" {
				return 1
			}
			return -1
		}
		if a.DueOn.Before(b.DueOn) {
			return -1
		}
		if a.DueOn.After(b.DueOn) {
			return 1
		}
		return int(a.ID - b.ID)
	})
}

func lookupLabel(id *int64, m map[int64]string) *string {
	if id == nil {
		return nil
	}
	if label, ok := m[*id]; ok {
		return &label
	}

	return nil
}

func memberNamesMap(ctx context.Context, firmID int64) (map[int64]string, error) {
	opts, err := loadMembers(ctx, firmID)
	if err != nil {
		return nil, err
	}
	out := make(map[int64]string, len(opts))
	for _, m := range opts {
		out[m.ID] = m.Name
	}

	return out, nil
}

func visibleCaseTitlesMap(ctx context.Context, userID, firmID int64) (map[int64]string, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return map[int64]string{}, err
	}
	visSQL, visArgs := viewer.VisibleCaseIDs(ctx)
	cases, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).
		WhereRaw("id IN ("+visSQL+")", visArgs...).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make(map[int64]string, len(cases))
	for i := range cases {
		out[cases[i].ID] = legalcase.TextOf(&cases[i]).Title
	}

	return out, nil
}

func loadMembers(ctx context.Context, firmID int64) ([]pages.ObligationMemberOption, error) {
	rows, err := db.Select[pages.ObligationMemberOption](ctx, `SELECT member.user_id AS id, users.name
		FROM firm_user AS member
		JOIN users ON users.id = member.user_id
		WHERE member.firm_id = ? AND member.active AND member.status = 'ativo' AND member.removed_at IS NULL
		ORDER BY users.name`, firmID)
	if rows == nil {
		rows = []pages.ObligationMemberOption{}
	}

	return rows, err
}

func loadCaseOptions(ctx context.Context, userID, firmID int64) ([]pages.ObligationCaseOption, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return []pages.ObligationCaseOption{}, err
	}
	visSQL, visArgs := viewer.VisibleCaseIDs(ctx)
	cases, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).
		WhereRaw("id IN ("+visSQL+")", visArgs...).OrderByDesc("id").Limit(200).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]pages.ObligationCaseOption, 0, len(cases))
	for i := range cases {
		out = append(out, pages.ObligationCaseOption{ID: cases[i].ID, Label: legalcase.TextOf(&cases[i]).Title})
	}

	return out, nil
}

func findVisible(r *web.Request, userID, firmID, id int64) (models.DocumentObligation, error) {
	row, err := model.Query[models.DocumentObligation]().WhereEq("firm_id", firmID).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.DocumentObligation{}, httperr.NotFound()
	}
	if err != nil {
		return models.DocumentObligation{}, err
	}
	visible, err := svc.VisibleTo(r, userID, firmID)
	if err != nil {
		return models.DocumentObligation{}, err
	}
	for _, candidate := range visible {
		if candidate.ID == row.ID {
			return row, nil
		}
	}

	return models.DocumentObligation{}, httperr.NotFound()
}

func findActionable(r *web.Request, userID, firmID, id int64) (models.DocumentObligation, error) {
	row, err := findVisible(r, userID, firmID, id)
	if err != nil {
		return models.DocumentObligation{}, err
	}
	if err := auth.Authorize(r, policies.ActOnDocumentObligation(&row)); err != nil {
		return models.DocumentObligation{}, err
	}

	return row, nil
}
