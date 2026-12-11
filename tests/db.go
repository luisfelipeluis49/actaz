package tests

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

// requireDatabase fails the test with a message that says what to do when no
// database is configured. A URL that only lives in .env is fine: the framework
// reads it, so the check looks only for the file, never at its content, and
// the URL is never printed (it may hold credentials).
func requireDatabase(t testing.TB) {
	t.Helper()

	if os.Getenv("DATABASE_URL") == "" && !fileExists(".env") {
		t.Fatal("DATABASE_URL is not set. Tests need PostgreSQL and a private database, never `actaz`: " +
			"createdb actaz_go_<n> && export DATABASE_URL='postgres://<you>@localhost/actaz_go_<n>?host=/var/run/postgresql' " +
			"(docs/migration/go-dev.md, docs/migration/go-testing.md)")
	}
}

// fileExists checks a path relative to the repository root.
func fileExists(name string) bool {
	_, file, _, _ := runtime.Caller(0)
	_, err := os.Stat(filepath.Join(filepath.Dir(file), "..", name))

	return err == nil
}
