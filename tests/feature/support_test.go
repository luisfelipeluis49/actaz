package feature_test

import (
	"net/url"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	demoAdmin        = "admin@gammarogoncalves.com.br"
	demoAutonomous   = "autonomo@gammarogoncalves.com.br"
	demoCollaborator = "colaborador@gammarogoncalves.com.br"
	demoPassword     = "password"
)

// seeded returns a client over a database that holds the seeded demo data.
func seeded(t *testing.T) *laraveltest.Client {
	t.Helper()

	return tests.New(t).Seed()
}

func fatal(t *testing.T, err error) {
	t.Helper()

	if err != nil {
		t.Fatal(err)
	}
}

// userNamed loads a seeded user by email.
func userNamed(t *testing.T, client *laraveltest.Client, email string) models.User {
	t.Helper()

	user, err := model.Query[models.User]().WhereEq("email", email).First(client.Context())
	fatal(t, err)

	return user
}

// membershipOf loads the first membership of a user.
func membershipOf(t *testing.T, client *laraveltest.Client, user models.User) models.FirmUser {
	t.Helper()

	member, err := model.Query[models.FirmUser]().WhereEq("user_id", user.ID).First(client.Context())
	fatal(t, err)

	return member
}

func login(email, password string) url.Values {
	return url.Values{"email": {email}, "password": {password}}
}

// rival is a second firm with its own administrator.
type rival struct {
	Firm   models.Firm
	Admin  models.User
	Member models.FirmUser
}

// newUser creates a user whose password is the demo password.
func newUser(t *testing.T, client *laraveltest.Client, name, email string) models.User {
	t.Helper()

	hashed, err := hash.Make(client.Context(), demoPassword)
	fatal(t, err)

	user := models.User{Name: name, Email: email, Password: hashed}
	fatal(t, model.Create(client.Context(), &user))

	return user
}

// otherFirm creates a firm that is not the demo firm, with one administrator.
func otherFirm(t *testing.T, client *laraveltest.Client) rival {
	t.Helper()

	ctx := client.Context()
	firm := models.Firm{Name: "Outro Escritório", Slug: "outro-escritorio"}
	fatal(t, model.Create(ctx, &firm))

	admin := newUser(t, client, "Dono do Outro", "dono@outro.example.test")

	profile, err := model.Query[models.Profile]().WhereEq("name", models.ProfileAdministrator).First(ctx)
	fatal(t, err)

	member := models.FirmUser{FirmID: firm.ID, UserID: admin.ID, ProfileID: profile.ID}
	fatal(t, model.Create(ctx, &member))

	return rival{Firm: firm, Admin: admin, Member: member}
}

func setColumn(t *testing.T, client *laraveltest.Client, table string, id int64, column string, value any) {
	t.Helper()

	_, err := db.Exec(client.Context(), "UPDATE "+table+" SET "+column+" = ? WHERE id = ?", value, id)
	fatal(t, err)
}
