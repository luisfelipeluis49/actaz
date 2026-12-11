package feature_test

import (
	"net/url"
	"testing"

	"go.laravel.com/db"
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

func login(email, password string) url.Values {
	return url.Values{"email": {email}, "password": {password}}
}

func setColumn(t *testing.T, client *laraveltest.Client, table string, id int64, column string, value any) {
	t.Helper()

	_, err := db.Exec(client.Context(), "UPDATE "+table+" SET "+column+" = ? WHERE id = ?", value, id)
	fatal(t, err)
}
