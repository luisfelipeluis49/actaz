// Package tests builds the application under test.
package tests

import (
	"testing"

	fw "go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/bootstrap"
)

// env overrides the environment so tests never reach a provider or a queue.
// Every provider key is blank, as in src/testing.rs, so no test can call out.
//
// APP_DEBUG is false because debug mode reads views from resources/views, which
// holds the Rust template until CUTOVER; the embedded go-views must be used.
var env = map[string]string{
	"APP_DEBUG":                    "false",
	"APP_ENV":                      "testing",
	"DJEN_FRESHNESS_ENABLED":       "false",
	"DJEN_IMPORT_ENABLED":          "false",
	"DOMICILIO_SYNC_ENABLED":       "false",
	"TJSP_CALENDAR_IMPORT_ENABLED": "false",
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

// New returns a client for the application with a refreshed database.
func New(t testing.TB, with ...laraveltest.Option) *laraveltest.Client {
	return NewWithRoutes(t, nil, with...)
}

// NewWithRoutes is New with extra routes, for tests that need a handler the
// application does not ship (a failing form, say). The routes run in the same
// web middleware group as the application's own.
func NewWithRoutes(
	t testing.TB, extra func(*routing.Router, *fw.Config), with ...laraveltest.Option,
) *laraveltest.Client {
	options := bootstrap.Options()

	if extra != nil {
		shipped := options.Routes.Web
		options.Routes.Web = func(route *routing.Router, cfg *fw.Config) {
			extra(route, cfg)
			shipped(route, cfg)
		}
	}

	base := []laraveltest.Option{laraveltest.Env(env), laraveltest.RefreshDatabase}

	return laraveltest.New(t, options, append(base, with...)...)
}
