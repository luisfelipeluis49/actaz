package seeders

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// demoPassword is the local demo password. It is hashed only when the
// environment is local or testing, and never reaches production.
const demoPassword = "password"

const (
	autonomousEmail = "autonomo@gammarogoncalves.com.br"
	supervisedEmail = "supervisionado@gammarogoncalves.com.br"
)

type demoUser struct{ Name, Email, Profile string }

var demoUserSeeds = []demoUser{
	{"Administrador Demo", "admin@gammarogoncalves.com.br", models.ProfileAdministrator},
	{"Advogado Autônomo Demo", autonomousEmail, models.ProfileAutonomousLawyer},
	{"Advogado Supervisionado Demo", supervisedEmail, models.ProfileSupervisedLawyer},
	{"Colaborador Demo", "colaborador@gammarogoncalves.com.br", models.ProfileCollaborator},
}

// demoUsers creates the four demo users with their memberships in the demo
// firm, then links the supervised lawyer to the autonomous one. It does nothing
// outside the local and testing environments.
func demoUsers(ctx context.Context) error {
	if !demoEnvironment(ctx) {
		return nil
	}

	demo, err := model.Query[models.Firm]().WhereEq("slug", demoFirmSlug).First(ctx)
	if err != nil {
		return err
	}

	for _, seed := range demoUserSeeds {
		if err := seedMember(ctx, demo.ID, seed); err != nil {
			return err
		}
	}

	return linkSupervisor(ctx, demo.ID)
}

func seedMember(ctx context.Context, firmID int64, seed demoUser) error {
	user, err := findOrCreateUser(ctx, seed)
	if err != nil {
		return err
	}

	return ensureMembership(ctx, firmID, user.ID, seed.Profile)
}

func ensureMembership(ctx context.Context, firmID, userID int64, profileName string) error {
	profile, err := model.Query[models.Profile]().WhereEq("name", profileName).First(ctx)
	if err != nil {
		return err
	}

	var kind *string
	if profileName == models.ProfileSupervisedLawyer {
		kind = ptr("estagiario")
	}

	_, _, err = model.FirstOrCreate[models.FirmUser](ctx,
		db.Values{"firm_id": firmID, "user_id": userID},
		db.Values{"profile_id": profile.ID, "supervision_kind": kind})

	return err
}

// findOrCreateUser returns the user with the seed's email. An existing user is
// returned as is: the password is not reset.
func findOrCreateUser(ctx context.Context, seed demoUser) (models.User, error) {
	existing, err := model.Query[models.User]().WhereEq("email", seed.Email).First(ctx)
	if err == nil {
		return existing, nil
	}

	hashed, err := hash.Make(ctx, demoPassword)
	if err != nil {
		return models.User{}, err
	}

	user := models.User{Name: seed.Name, Email: seed.Email, Password: hashed}

	return user, model.Create(ctx, &user)
}

// linkSupervisor makes the autonomous lawyer the supervisor of the supervised
// demo lawyer, once, as the Rust seeder does.
func linkSupervisor(ctx context.Context, firmID int64) error {
	_, err := db.Exec(ctx, `UPDATE firm_user AS member
		SET supervision_kind = 'estagiario', supervisor_membership_id = supervisor.id
		FROM firm_user AS supervisor
		JOIN users AS supervisor_user ON supervisor_user.id = supervisor.user_id
		JOIN users AS member_user ON member_user.email = ?
		WHERE member.firm_id = ? AND supervisor.firm_id = member.firm_id
			AND supervisor_user.email = ? AND supervisor.active
			AND member.user_id = member_user.id AND member.active
			AND member.profile_name = 'SupervisedLawyer'
			AND member.supervisor_membership_id IS NULL`, supervisedEmail, firmID, autonomousEmail)

	return err
}
