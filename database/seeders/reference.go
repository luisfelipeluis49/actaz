package seeders

import (
	"context"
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

// profiles creates the missing profiles, matched by name.
func profiles(ctx context.Context) error {
	now := date.Now(ctx)
	rows := make([]db.Values, 0, len(profileSeeds))

	for _, p := range profileSeeds {
		rows = append(rows, db.Values{
			"name": p.Name, "label_pt": p.Label, "description": p.Description,
			"created_at": now, "updated_at": now,
		})
	}

	_, err := db.Table("profiles").InsertOrIgnore(ctx, rows...)

	return err
}

// permissions creates the missing permission keys. An existing key keeps its
// stored area and description.
func permissions(ctx context.Context) error {
	now := date.Now(ctx)
	rows := make([]db.Values, 0, len(permissionSeeds))

	for _, p := range permissionSeeds {
		rows = append(rows, db.Values{
			"key": p.Key, "area": p.Area, "description": p.Description,
			"created_at": now, "updated_at": now,
		})
	}

	_, err := db.Table("permissions").InsertOrIgnore(ctx, rows...)

	return err
}

// grants gives the Administrator every permission that exists and the other
// profiles their listed keys. It only adds: a key removed from the seeder
// stays granted.
func grants(ctx context.Context) error {
	const everyKey = `INSERT INTO profile_permission (profile_id, permission_id)
		SELECT profiles.id, permissions.id FROM profiles CROSS JOIN permissions
		WHERE profiles.name = ? ON CONFLICT (profile_id, permission_id) DO NOTHING`

	if _, err := db.Exec(ctx, everyKey, models.ProfileAdministrator); err != nil {
		return err
	}

	for name, keys := range profileGrants {
		if err := grantKeys(ctx, name, keys); err != nil {
			return err
		}
	}

	return nil
}

func grantKeys(ctx context.Context, profile string, keys []string) error {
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
