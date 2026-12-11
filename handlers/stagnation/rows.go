package stagnation

import (
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
)

// rowsOf builds one row per alert, in order. The alerts are already limited to
// visible cases; the titles and numbers come from the case's real text.
func rowsOf(r *web.Request, alerts []models.StagnationAlert) ([]pages.AlertRow, error) {
	cases, err := casesOf(r, alerts)
	if err != nil {
		return nil, err
	}
	names, err := namesOf(r, alerts)
	if err != nil {
		return nil, err
	}
	user := models.CurrentUser(r)
	rows := make([]pages.AlertRow, 0, len(alerts))
	for _, a := range alerts {
		row := rowOf(a, cases[a.LegalCaseID], names)
		row.CanDismiss = policies.CanDismiss(r, a, user)
		rows = append(rows, row)
	}

	return rows, nil
}

func rowOf(a models.StagnationAlert, c *models.LegalCase, names map[int64]string) pages.AlertRow {
	row := pages.AlertRow{
		ID: a.ID, LegalCaseID: a.LegalCaseID, LastMovementOn: a.LastMovementOn, DaysWithoutMovement: a.DaysWithoutMovement,
		ThresholdDays: a.ThresholdDays, Status: a.Status, Kind: a.Kind, Stage: a.Stage, LegalDate: a.LegalDate,
		DismissedReason: a.DismissedReason, DismissedUntil: a.DismissedUntil,
	}
	if c != nil {
		text := legalcase.TextOf(c)
		row.CaseTitle, row.CaseNumber, row.PracticeArea = text.Title, text.CaseNumber, c.PracticeArea
	}
	if a.ResponsibleUserID != nil {
		if name, ok := names[*a.ResponsibleUserID]; ok {
			row.ResponsibleName = &name
		}
	}

	return row
}

// casesOf loads the alerts' cases through the visibility rule.
func casesOf(r *web.Request, alerts []models.StagnationAlert) (map[int64]*models.LegalCase, error) {
	found := map[int64]*models.LegalCase{}
	if len(alerts) == 0 {
		return found, nil
	}
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(r)
	rows, err := model.Query[models.LegalCase]().WhereIn("id", caseIDs(alerts)).WhereRaw("id IN ("+visible+")", args...).Get(r)
	for i := range rows {
		found[rows[i].ID] = &rows[i]
	}

	return found, err
}

func caseIDs(alerts []models.StagnationAlert) []int64 {
	ids := make([]int64, 0, len(alerts))
	for _, a := range alerts {
		ids = append(ids, a.LegalCaseID)
	}

	return ids
}

// namesOf maps the responsible lawyers' ids to their names.
func namesOf(r *web.Request, alerts []models.StagnationAlert) (map[int64]string, error) {
	names := map[int64]string{}
	var ids []int64
	for _, a := range alerts {
		if a.ResponsibleUserID != nil {
			ids = append(ids, *a.ResponsibleUserID)
		}
	}
	if len(ids) == 0 {
		return names, nil
	}
	users, err := model.Query[models.User]().WhereIn("id", ids).Get(r)
	for _, u := range users {
		names[u.ID] = u.Name
	}

	return names, err
}

func areaOptions() []pages.SelectOption {
	options := make([]pages.SelectOption, 0, len(practiceareas.All))
	for _, area := range practiceareas.All {
		options = append(options, pages.SelectOption{Value: area.Slug, Label: area.Title})
	}

	return options
}
