package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/tests"
)

const identitySettings = "/adm/site-identity"

const defaultDestination = "Estados Unidos e demais países onde o Google mantém infraestrutura"

// validSettings is a complete identity form, as the administrator submits it.
func validSettings() map[string]any {
	return map[string]any{
		"responsible_name":               "Sociedade Exemplo",
		"registrations":                  "sp 001.234\nRJ 5678B",
		"revocation_email":               "privacidade@example.test",
		"revocation_phone":               "+55 (11) 99987-6543",
		"transfer_mechanism":             "anpd_standard_contractual_clauses",
		"transfer_destination_countries": defaultDestination,
	}
}

// settingsWithDestination is validSettings with other destination countries.
func settingsWithDestination(countries string) map[string]any {
	settings := validSettings()
	settings["transfer_destination_countries"] = countries

	return settings
}

func identityPathOf(firm *tests.Firm) string {
	return fmt.Sprintf("%s/%d", identitySettings, firm.Model.ID)
}

// adminClient is the firm's administrator, with redirects left visible.
func adminClient(firm *tests.Firm) *laraveltest.Client {
	return firm.Admin().Client().WithoutRedirects()
}

// activityRow is what the tests read back of an activity_log entry.
type activityRow struct {
	UserID   *int64 `db:"user_id"`
	Metadata string `db:"metadata"`
}

func activityRows(t *testing.T, firm *tests.Firm, action string) []activityRow {
	t.Helper()

	rows, err := db.Select[activityRow](firm.Client.Context(),
		"SELECT user_id, metadata::text AS metadata FROM activity_log WHERE firm_id = ? AND action = ? ORDER BY id",
		firm.Model.ID, action)
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func countActivity(t *testing.T, firm *tests.Firm, action string) int {
	t.Helper()

	return len(activityRows(t, firm, action))
}
