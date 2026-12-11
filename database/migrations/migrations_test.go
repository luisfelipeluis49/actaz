package migrations_test

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"net/url"
	"os"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/db/postgres"

	"github.com/luisfelipeluis49/actaz/database/migrations"
)

// Counts of the schema snapshot (docs/migration/contract/schema.sql).
const (
	snapshotTables    = 185
	snapshotViews     = 1
	snapshotTriggers  = 148
	snapshotFunctions = 112
	snapshotFKs       = 501
)

// scratch creates a private database next to DATABASE_URL's and drops it after
// the test; it never touches the database DATABASE_URL names.
func scratch(t *testing.T) (context.Context, *db.DB, db.Migrator) {
	t.Helper()
	base := os.Getenv("DATABASE_URL")
	if base == "" {
		t.Skip("DATABASE_URL is not set")
	}
	ctx := context.Background()
	u, err := url.Parse(base)
	if err != nil {
		t.Fatal(err)
	}
	name := strings.TrimPrefix(u.Path, "/") + "_mig_" + randomHex(t)
	admin := open(t, base)
	exec(t, ctx, admin, "create database "+quoteIdent(name))
	t.Cleanup(func() { _, _ = admin.Exec(ctx, "drop database if exists "+quoteIdent(name)+" with (force)") })
	u.Path = "/" + name
	conn := open(t, u.String())

	return ctx, conn, db.Migrator{DB: conn, Migrations: migrations.All}
}

// randomHex returns 8 random bytes as hex, so concurrent runs never share a name.
func randomHex(t *testing.T) string {
	t.Helper()
	b := make([]byte, 8)
	if _, err := rand.Read(b); err != nil {
		t.Fatal(err)
	}

	return hex.EncodeToString(b)
}

// quoteIdent quotes a PostgreSQL identifier.
func quoteIdent(name string) string {
	return `"` + strings.ReplaceAll(name, `"`, `""`) + `"`
}

func open(t *testing.T, rawURL string) *db.DB {
	t.Helper()
	conn, err := db.Open(db.Config{URL: rawURL, MaxConnections: 4}, postgres.Driver)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = conn.Close() })

	return conn
}

func exec(t *testing.T, ctx context.Context, conn *db.DB, query string, args ...any) {
	t.Helper()
	if _, err := conn.Exec(ctx, query, args...); err != nil {
		t.Fatalf("%s: %v", query, err)
	}
}

func count(t *testing.T, ctx context.Context, conn *db.DB, query string) int {
	t.Helper()
	rows, err := conn.Select[int](ctx, query)
	if err != nil || len(rows) != 1 {
		t.Fatalf("%s: %v %v", query, rows, err)
	}

	return rows[0]
}

// snapshotChecks pairs each snapshot count with the catalog query that measures it.
var snapshotChecks = map[string]struct {
	want  int
	query string
}{
	"tables": {snapshotTables,
		"select count(*) from information_schema.tables " +
			"where table_schema = 'public' and table_type = 'BASE TABLE'"},
	"views": {snapshotViews,
		"select count(*) from information_schema.views where table_schema = 'public'"},
	"triggers": {snapshotTriggers,
		"select count(*) from pg_trigger where not tgisinternal"},
	"functions": {snapshotFunctions,
		"select count(*) from pg_proc p where pronamespace = 'public'::regnamespace " +
			"and not exists (select 1 from pg_depend d where d.objid = p.oid and d.deptype = 'e')"},
	"foreign keys": {snapshotFKs,
		"select count(*) from pg_constraint where contype = 'f' and connamespace = 'public'::regnamespace"},
}

func TestMigrationsBuildTheSnapshot(t *testing.T) {
	ctx, conn, migrator := scratch(t)
	if _, err := migrator.Fresh(ctx); err != nil {
		t.Fatal(err)
	}
	for name, c := range snapshotChecks {
		if got := count(t, ctx, conn, c.query); got != c.want {
			t.Errorf("%s: got %d, want %d", name, got, c.want)
		}
	}
}

func TestMigratorIsIdempotent(t *testing.T) {
	ctx, conn, migrator := scratch(t)
	first, err := migrator.Fresh(ctx)
	if err != nil {
		t.Fatal(err)
	}
	t.Run("fresh twice runs every migration again", func(t *testing.T) { freshAgain(t, ctx, migrator, first) })
	t.Run("migrate after fresh has nothing to run", func(t *testing.T) { migrateIsNoop(t, ctx, migrator) })
	t.Run("the migrations table has one row per migration", func(t *testing.T) {
		if rows := count(t, ctx, conn, "select count(*) from migrations"); rows != first {
			t.Fatalf("migrations table has %d rows, want %d", rows, first)
		}
	})
}

func freshAgain(t *testing.T, ctx context.Context, migrator db.Migrator, first int) {
	if second, err := migrator.Fresh(ctx); err != nil || second != first {
		t.Fatalf("second fresh: ran %d (first %d), err %v", second, first, err)
	}
}

func migrateIsNoop(t *testing.T, ctx context.Context, migrator db.Migrator) {
	if again, err := migrator.Migrate(ctx); err != nil || again != 0 {
		t.Fatalf("migrate after fresh: ran %d, err %v", again, err)
	}
}
