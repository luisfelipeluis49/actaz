package feature_test

import (
	"regexp"
	"testing"

	"go.laravel.com/laraveltest"
)

var pageVersion = regexp.MustCompile(`"version":"([^"]*)"`)

// visiting returns client making Inertia visits. The asset version is the hash of
// the Vite manifest, so it differs once `npm run build` has run; the helper reads
// it from a full page load, and the tests pass with or without a build.
func visiting(t *testing.T, client *laraveltest.Client) *laraveltest.Client {
	t.Helper()

	match := pageVersion.FindStringSubmatch(client.Get("/").AssertOK().Body)
	if match == nil {
		t.Fatal("the home page carries no version")
	}

	return client.WithHeader("X-Inertia", "true").WithHeader("X-Inertia-Version", match[1])
}
