package members

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sod"
)

type areaRow struct {
	MemberID int64  `db:"firm_user_id"`
	Area     string `db:"practice_area"`
}

func areasByMember(ctx context.Context, firmID int64) (map[int64][]string, error) {
	rows, err := db.Select[areaRow](ctx,
		`SELECT firm_user_id, practice_area FROM firm_user_practice_areas WHERE firm_id = ?`, firmID)

	byMember := map[int64][]string{}
	for _, row := range rows {
		byMember[row.MemberID] = append(byMember[row.MemberID], row.Area)
	}

	return byMember, err
}

func oabByUser(ctx context.Context, firmID int64) (map[int64][]pages.OabRegistrationRow, error) {
	rows, err := model.Query[models.MemberOABRegistration]().WhereEq("firm_id", firmID).OrderBy("id").Get(ctx)

	byUser := map[int64][]pages.OabRegistrationRow{}
	for _, row := range rows {
		byUser[row.UserID] = append(byUser[row.UserID], pages.OabRegistrationRow{
			ID: row.ID, Number: row.Number, State: row.State, Kind: row.Kind, Active: row.Active,
		})
	}

	return byUser, err
}

func profileRows(ctx context.Context) ([]pages.ProfileRow, error) {
	profiles, err := model.Query[models.Profile]().OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}

	rows := make([]pages.ProfileRow, 0, len(profiles))
	for _, profile := range profiles {
		row, err := profileRow(ctx, profile)
		if err != nil {
			return nil, err
		}

		rows = append(rows, row)
	}

	return rows, nil
}

func profileRow(ctx context.Context, profile models.Profile) (pages.ProfileRow, error) {
	keys, err := profileKeys(ctx, profile.ID)

	return pages.ProfileRow{
		ID: profile.ID, Name: profile.Name, LabelPT: profile.LabelPT, Description: profile.Description,
		SodConflicts: sod.ProfileConflicts(keys),
	}, err
}

func profileKeys(ctx context.Context, profileID int64) ([]string, error) {
	type keyRow struct {
		Key string `db:"key"`
	}
	rows, err := db.Select[keyRow](ctx, `SELECT permissions.key FROM profile_permission
		JOIN permissions ON permissions.id = profile_permission.permission_id
		WHERE profile_permission.profile_id = ?`, profileID)

	keys := make([]string, 0, len(rows))
	for _, row := range rows {
		keys = append(keys, row.Key)
	}

	return keys, err
}
