// Package tests builds the application under test.
package tests

import (
	"maps"
	"testing"

	laravel "go.laravel.com"
	fw "go.laravel.com/config"
	"go.laravel.com/httpclient"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/bootstrap"
)

// baseEnv overrides the environment so tests never reach a provider or a queue.
// Every provider key is blank, as in src/testing.rs, so no test can call out.
//
// APP_DEBUG is false because debug mode reads views from resources/views, which
// holds the Rust template until CUTOVER; the embedded go-views must be used.
var baseEnv = map[string]string{
	"APP_DEBUG":                    "false",
	"APP_ENV":                      "testing",
	"DJEN_FRESHNESS_ENABLED":       "false",
	"DJEN_IMPORT_ENABLED":          "false",
	"DOMICILIO_SYNC_ENABLED":       "false",
	"TJSP_CALENDAR_IMPORT_ENABLED": "false",
	"BCRYPT_ROUNDS":                "4",
	"INERTIA_SSR":                  "false",
	"JUDIT_API_KEY":                "",
	"GEMINI_API_KEY":               "",
	"GEMINI_PAID_SERVICES":         "false",
	"MICROSOFT_CLIENT_ID":          "",
	"MICROSOFT_CLIENT_SECRET":      "",
	"OTEL_SDK_DISABLED":            "true",
	"SENTRY_DSN":                   "",
	"WHATSAPP_APP_SECRET":          "",
	"WHATSAPP_PROVIDER":            "fake",
	"ZAPSIGN_API_TOKEN":            "",
}

// testEnv returns a copy, so no test can change the environment of another.
func testEnv() map[string]string { return maps.Clone(baseEnv) }

// New returns a client for the application with a refreshed database.
//
// The database holds the committed reference data (profiles, permissions and
// their grants) and every test runs in a transaction that rolls back, so tests
// may run in parallel as long as they create rows with unique keys (the
// factories do). Create one New per test: a second one blocks on the first
// one's transaction, so use client.NewBrowser() for a second visitor.
func New(t testing.TB, with ...laraveltest.Option) *laraveltest.Client {
	t.Helper()

	return NewWithRoutes(t, nil, with...)
}

// NewWithRoutes is New with extra routes, for tests that need a handler the
// application does not ship (a failing form, say). The routes run in the same
// web middleware group as the application's own.
func NewWithRoutes(
	t testing.TB, extra func(*routing.Router, *fw.Config), with ...laraveltest.Option,
) *laraveltest.Client {
	t.Helper()

	client, _ := newClient(t, extra, with...)

	return client
}

// newClient is NewWithRoutes that also returns the test's log of refused dials.
func newClient(
	t testing.TB, extra func(*routing.Router, *fw.Config), with ...laraveltest.Option,
) (*laraveltest.Client, *dialLog) {
	t.Helper()
	requireDatabase(t)
	guardDefaultTransport()

	log := &dialLog{}
	failOnStrayDials(t, log)

	options := bootstrap.Options()
	options.HTTP = guardHTTP(options.HTTP, log)
	addRoutes(&options, extra)

	return laraveltest.New(t, options, append(baseOptions(), with...)...), log
}

// baseOptions are the same for every test of a package: the framework
// refuses a mix of SeedOnce arguments.
func baseOptions() []laraveltest.Option {
	return []laraveltest.Option{
		laraveltest.Env(testEnv()), laraveltest.RefreshDatabase, laraveltest.SeedOnce(baselineSeeders()...),
	}
}

// addRoutes registers extra before the shipped routes.
func addRoutes(options *laravel.Options, extra func(*routing.Router, *fw.Config)) {
	if extra == nil {
		return
	}

	shipped := options.Routes.Web
	options.Routes.Web = func(route *routing.Router, cfg *fw.Config) {
		extra(route, cfg)
		shipped(route, cfg)
	}
}

// baselineSeeders are committed once into each test database copy: global
// reference data every test may rely on, and nothing that depends on the
// environment (no demo firm or users, which tests that seed them add). The court
// calendar is global reference data too: the deadline tests rely on its TJSP holidays.
func baselineSeeders() []string { return []string{"access-control", "court-calendar"} }

// guardHTTP makes the application's HTTP client dial only this machine.
func guardHTTP(next func(*httpclient.Client) *httpclient.Client, log *dialLog) func(*httpclient.Client) *httpclient.Client {
	return func(client *httpclient.Client) *httpclient.Client {
		if next != nil {
			client = next(client)
		}

		return client.Transport(guardedTransport(log))
	}
}
