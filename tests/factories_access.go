package tests

import (
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

func loadProfile(t testing.TB, client *laraveltest.Client, name string) models.Profile {
	t.Helper()

	profile, err := model.Query[models.Profile]().WhereEq("name", name).First(client.Context())
	if err != nil {
		t.Fatalf("profile %q is not in the test database: %v", name, err)
	}

	return profile
}

func keysOf(t testing.TB, client *laraveltest.Client, profileID int64) []string {
	t.Helper()

	keys, err := tenancy.PermissionKeys(client.Context(), profileID)
	if err != nil {
		t.Fatal(err)
	}

	return keys
}

// newProfile creates a profile holding exactly the given permission keys.
func newProfile(t testing.TB, client *laraveltest.Client, keys []string) models.Profile {
	t.Helper()

	name := Unique("Perfil")
	profile := models.Profile{Name: name, LabelPT: name, Description: "Perfil de teste"}
	Insert(t, client, &profile)

	for _, key := range keys {
		grant(t, client, profile.ID, key)
	}

	return profile
}

func grant(t testing.TB, client *laraveltest.Client, profileID int64, key string) {
	t.Helper()

	permission, err := model.Query[models.Permission]().WhereEq("key", key).First(client.Context())
	if err != nil {
		t.Fatalf("permission %q does not exist (seeds.md lists the keys): %v", key, err)
	}

	Insert(t, client, &models.ProfilePermission{ProfileID: profileID, PermissionID: permission.ID})
}
