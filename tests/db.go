package tests

import (
	"os"
	"path/filepath"
	"runtime"
	"strings"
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

	if os.Getenv("CI") == "" && namesActaz(os.Getenv("DATABASE_URL")) {
		t.Fatal("DATABASE_URL names the `actaz` database, which belongs to the owner. " +
			"Use a private database such as actaz_go_<n> (docs/migration/go-dev.md). CI is exempt: its service database has that name.")
	}
}

// namesActaz is the Go form of scripts/guard-go-database.sh, and
// scripts/test_guard_go_database.sh proves the rule it copies: the database
// is `actaz` as the last path segment, or as dbname=actaz in a key=value DSN
// or in the query string. Only the database `actaz` itself is refused.
func namesActaz(databaseURL string) bool {
	url := strings.ToLower(databaseURL)

	if dbnameActaz(url) || strings.Contains(url, "?dbname=actaz") {
		return true
	}

	path := url
	if cut := strings.IndexAny(url, "?#"); cut >= 0 {
		path = url[:cut]
	}

	path = strings.TrimRight(path, "/")

	return path[strings.LastIndex(path, "/")+1:] == "actaz"
}

// dbnameActaz finds dbname=actaz ending the string or followed by & # or a space.
func dbnameActaz(url string) bool {
	const key = "dbname=actaz"

	for offset := 0; ; {
		i := strings.Index(url[offset:], key)
		if i < 0 {
			return false
		}

		end := offset + i + len(key)
		if end == len(url) || strings.ContainsRune("&# ", rune(url[end])) {
			return true
		}

		offset = end
	}
}

// fileExists checks a path relative to the repository root.
func fileExists(name string) bool {
	_, file, _, _ := runtime.Caller(0)
	_, err := os.Stat(filepath.Join(filepath.Dir(file), "..", name))

	return err == nil
}
