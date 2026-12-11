package seeders

import (
	"context"
	"slices"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

type permissionSeed struct{ Key, Area, Description string }

type profileSeed struct{ Name, Label, Description string }

// profileSeeds are the four access profiles, in the order of seeds.md.
var profileSeeds = []profileSeed{
	{models.ProfileAdministrator, "Administrador", "Acesso total de gestão, permissões e financeiro do escritório."},
	{models.ProfileAutonomousLawyer, "Advogado Autônomo", "Gestão completa de processos, prazos, documentos e clientes próprios."},
	{models.ProfileSupervisedLawyer, "Advogado Supervisionado", "Atuação em processos e prazos sob revisão de advogado supervisor."},
	{models.ProfileCollaborator, "Colaborador", "Apoio operacional em agenda, tarefas e triagem inicial."},
}

type keyRow struct{ Key string }

// accessControl seeds profiles, permission keys and grants together, because a
// grant is only owed for what this run created: a grant an administrator
// revoked must stay revoked on a reseed (seeds.md: only new keys get granted).
// So it learns which profiles and keys are new from INSERT ... RETURNING and
// grants only those.
func accessControl(ctx context.Context) error {
	now := date.Now(ctx)

	newProfiles, err := insertNew(ctx, "profiles", "name", "name, label_pt, description, created_at, updated_at", profileRows(now))
	if err != nil {
		return err
	}

	newKeys, err := insertNew(ctx, "permissions", "key", "key, area, description, created_at, updated_at", permissionRows(now))
	if err != nil {
		return err
	}

	return grantNew(ctx, newProfiles, newKeys)
}

func profileRows(now any) [][]any {
	rows := make([][]any, 0, len(profileSeeds))

	for _, p := range profileSeeds {
		rows = append(rows, []any{p.Name, p.Label, p.Description, now, now})
	}

	return rows
}

func permissionRows(now any) [][]any {
	rows := make([][]any, 0, len(permissionSeeds))

	for _, p := range permissionSeeds {
		rows = append(rows, []any{p.Key, p.Area, p.Description, now, now})
	}

	return rows
}

// insertNew inserts the rows that do not exist yet and returns the natural
// keys of the ones it created. An existing row keeps its stored content.
func insertNew(ctx context.Context, table, keyColumn, columns string, rows [][]any) ([]string, error) {
	marks := make([]string, 0, len(rows))
	args := make([]any, 0, len(rows)*5)

	for _, row := range rows {
		marks = append(marks, "("+strings.TrimSuffix(strings.Repeat("?, ", len(row)), ", ")+")")
		args = append(args, row...)
	}

	created, err := db.Select[keyRow](ctx, "INSERT INTO "+table+" ("+columns+") VALUES "+strings.Join(marks, ", ")+
		" ON CONFLICT DO NOTHING RETURNING "+keyColumn+` AS "key"`, args...)
	if err != nil {
		return nil, err
	}

	keys := make([]string, 0, len(created))
	for _, row := range created {
		keys = append(keys, row.Key)
	}

	return keys, nil
}

// grantNew gives each profile the keys it is owed from this run: all it is
// entitled to when the profile is new, otherwise only the entitled keys that
// are new too.
func grantNew(ctx context.Context, newProfiles, newKeys []string) error {
	for _, p := range profileSeeds {
		owed := entitled(p.Name)

		if !slices.Contains(newProfiles, p.Name) {
			owed = slices.DeleteFunc(slices.Clone(owed), func(key string) bool { return !slices.Contains(newKeys, key) })
		}

		if err := grantKeys(ctx, p.Name, owed); err != nil {
			return err
		}
	}

	return nil
}

// entitled lists the keys a profile holds in seeds.md: the Administrator
// holds every key, the others the keys of their column.
func entitled(profile string) []string {
	if profile != models.ProfileAdministrator {
		return profileGrants[profile]
	}

	keys := make([]string, 0, len(permissionSeeds))
	for _, p := range permissionSeeds {
		keys = append(keys, p.Key)
	}

	return keys
}

func grantKeys(ctx context.Context, profile string, keys []string) error {
	if len(keys) == 0 {
		return nil
	}

	marks := strings.TrimSuffix(strings.Repeat("?, ", len(keys)), ", ")
	args := []any{profile}

	for _, key := range keys {
		args = append(args, key)
	}

	_, err := db.Exec(ctx, `INSERT INTO profile_permission (profile_id, permission_id)
		SELECT profiles.id, permissions.id FROM profiles CROSS JOIN permissions
		WHERE profiles.name = ? AND permissions.key IN (`+marks+`)
		ON CONFLICT (profile_id, permission_id) DO NOTHING`, args...)

	return err
}
