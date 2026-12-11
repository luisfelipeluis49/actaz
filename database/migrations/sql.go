package migrations

import (
	"context"
	"embed"
	"fmt"

	"go.laravel.com/db"
)

// sqlFiles holds one SQL file per migration, generated from the schema snapshot.
//
//go:embed sql/*.sql
var sqlFiles embed.FS

// runSQL returns a migration that runs the embedded script of the same name.
// The script goes to PostgreSQL unprepared and unbound, so `?`, `$$` bodies and
// several statements pass through untouched; the migrator's transaction makes
// it all-or-nothing.
func runSQL(name string) func(ctx context.Context) error {
	return func(ctx context.Context) error {
		script, err := sqlFiles.ReadFile("sql/" + name + ".sql")
		if err != nil {
			return fmt.Errorf("reading migration script %s: %w", name, err)
		}
		_, err = db.From(ctx).Unprepared(ctx, string(script))

		return err
	}
}

// createExtensions runs the extensions script and, when it fails, says what to
// do: `vector` needs a superuser, so the owner creates it once in template1
// (or in the target database) and the app role never has to.
func createExtensions(ctx context.Context) error {
	if err := runSQL("2026_12_12_000100_create_extensions")(ctx); err != nil {
		return fmt.Errorf("creating the pg_trgm, unaccent and vector extensions failed "+
			"(vector needs a superuser: run `CREATE EXTENSION vector` in template1 or in this database): %w", err)
	}

	return nil
}
