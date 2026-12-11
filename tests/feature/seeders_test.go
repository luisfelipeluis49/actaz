package feature_test

import (
	"os"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// tablesSeeded are the tables the seeders write; the counts come from seeds.md.
var tablesSeeded = map[string]int{
	"firms": 1, "users": 4, "firm_user": 4, "profiles": 4, "permissions": 58,
	"profile_permission": 119, "funnel_stages": 6, "rate_bands": 6, "firm_tax_profiles": 1,
	"finance_categories": 18, "courts": 5, "court_units": 6, "court_calendar_years": 8, "calendar_entries": 107, "stagnation_rules": 1, "intake_checklist_templates": 2,
}

// seedsContract is the contract the counts and the matrix come from, relative
// to this package (go test runs in tests/feature).
const seedsContract = "../../docs/migration/contract/seeds.md"

func count(t *testing.T, client *laraveltest.Client, table string) int {
	t.Helper()

	n, err := db.Table(table).Count(client.Context())
	if err != nil {
		t.Fatalf("count %s: %v", table, err)
	}

	return n
}

func assertCounts(t *testing.T, client *laraveltest.Client, want map[string]int) {
	t.Helper()

	for table, rows := range want {
		if got := count(t, client, table); got != rows {
			t.Errorf("table %s has %d rows, want %d (contract: %s)", table, got, rows, seedsContract)
		}
	}
}

func TestSeedingBuildsTheReferenceData(t *testing.T) {
	client := tests.New(t).Seed()

	assertCounts(t, client, tablesSeeded)
}

func TestSeedingASecondTimeChangesNoRowCount(t *testing.T) {
	client := tests.New(t).Seed()
	client.Seed()

	assertCounts(t, client, tablesSeeded)
}

var matrixProfiles = []string{"Administrator", "AutonomousLawyer", "SupervisedLawyer", "Collaborator"}

// readContract returns seeds.md, failing with the path it tried.
func readContract(t *testing.T) string {
	t.Helper()

	body, err := os.ReadFile(seedsContract)
	if err != nil {
		t.Fatalf("the seeds contract %s cannot be read: %v", seedsContract, err)
	}

	return string(body)
}

// matrix parses the grants matrix of seeds.md, the contract the seeder must meet:
// profile name -> permission keys it holds.
func matrix(t *testing.T) map[string][]string {
	t.Helper()

	grants := map[string][]string{}

	for line := range strings.SplitSeq(readContract(t), "\n") {
		cells := strings.Split(line, "|")
		if len(cells) != 11 || !strings.HasPrefix(strings.TrimSpace(cells[2]), "`") {
			continue
		}

		addRow(grants, matrixProfiles, cells)
	}

	return grants
}

// addRow records the profiles whose column holds an x in one matrix row.
func addRow(grants map[string][]string, profiles, cells []string) {
	key := strings.Trim(strings.TrimSpace(cells[2]), "`")

	for i, name := range profiles {
		if strings.TrimSpace(cells[6+i]) == "x" {
			grants[name] = append(grants[name], key)
		}
	}
}

type grantRow struct {
	Profile string `db:"profile"`
	Key     string `db:"key"`
}

func TestThePermissionMatrixIsTheOneInTheContract(t *testing.T) {
	want := matrix(t)
	got, total := seededGrants(t, seeded(t))

	for profile, keys := range want {
		slices.Sort(keys)
		slices.Sort(got[profile])

		if !slices.Equal(keys, got[profile]) {
			t.Errorf("%s: seeded %v, contract %v", profile, got[profile], keys)
		}
	}

	if total != 119 || len(want) != 4 {
		t.Errorf("%d grants for %d profiles, want 119 for 4", total, len(want))
	}
}

// seededGrants reads profile name -> keys from the database, and the row count.
func seededGrants(t *testing.T, client *laraveltest.Client) (map[string][]string, int) {
	t.Helper()

	rows, err := db.Select[grantRow](client.Context(), `SELECT profiles.name AS profile, permissions.key AS key
		FROM profile_permission JOIN profiles ON profiles.id = profile_permission.profile_id
		JOIN permissions ON permissions.id = profile_permission.permission_id`)
	fatal(t, err)

	got := map[string][]string{}
	for _, row := range rows {
		got[row.Profile] = append(got[row.Profile], row.Key)
	}

	return got, len(rows)
}

func TestASecondSeedKeepsEditedContent(t *testing.T) {
	client := seeded(t)
	ctx := client.Context()

	_, err := db.Exec(ctx, `UPDATE firms SET name = 'Nome editado'`)
	fatal(t, err)
	_, err = db.Exec(ctx, `UPDATE permissions SET description = 'Descrição editada' WHERE key = 'agenda.view'`)
	fatal(t, err)

	client.Seed()

	client.AssertDatabaseHas("firms", db.Values{"name": "Nome editado"}).
		AssertDatabaseHas("permissions", db.Values{"key": "agenda.view", "description": "Descrição editada"})
	assertCounts(t, client, map[string]int{"firms": 1, "permissions": 58})
}

// A grant revoked by hand stays revoked: a reseed only grants new keys.
func TestARevokedGrantStaysRevokedAfterAReseed(t *testing.T) {
	client := seeded(t)

	_, err := db.Exec(client.Context(), `DELETE FROM profile_permission WHERE permission_id =
		(SELECT id FROM permissions WHERE key = 'agenda.view') AND profile_id =
		(SELECT id FROM profiles WHERE name = 'Collaborator')`)
	fatal(t, err)

	client.Seed()

	got, total := seededGrants(t, client)
	if slices.Contains(got["Collaborator"], "agenda.view") || total != 118 {
		t.Errorf("a reseed re-added the revoked grant (%d grants, want 118)", total)
	}
}

func TestTheDemoUsersCarryTheDemoPasswordInTesting(t *testing.T) {
	client := seeded(t)

	if user := userNamed(t, client, demoAdmin); !hash.Check(demoPassword, user.Password) {
		t.Error("the demo password does not match in testing")
	}
}

func TestProductionSeedsNoDemoUsersAndNoSiteIdentity(t *testing.T) {
	prod := tests.New(t, laraveltest.Env(map[string]string{"APP_ENV": "production"})).Seed()
	assertCounts(t, prod, map[string]int{"users": 0, "firm_user": 0, "firms": 1, "permissions": 58})
	prod.AssertDatabaseHas("firms", db.Values{"slug": "gammaro-goncalves", "public_site_identity": nil})
}

func TestANewFirmGetsItsReferenceRowsFromTheTriggers(t *testing.T) {
	client := tests.New(t)
	fatal(t, model.Create(client.Context(), &models.Firm{Name: "Novo", Slug: "novo"}))

	assertCounts(t, client, map[string]int{"funnel_stages": 6, "rate_bands": 6, "firm_tax_profiles": 1})
}
