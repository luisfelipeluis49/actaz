// Package tests builds the application under test.
package tests

import (
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/bootstrap"
)

// env overrides the environment so tests never reach a provider or a queue.
var env = map[string]string{
	"APP_ENV":              "testing",
	"APP_DEBUG":            "true",
	"BCRYPT_ROUNDS":        "4",
	"BROADCAST_CONNECTION": "discard",
	"CACHE_STORE":          "memory",
	"FEATURE_STORE":        "memory",
	"INERTIA_SSR":          "false",
	"MAIL_MAILER":          "log",
	"OTEL_SDK_DISABLED":    "true",
	"QUEUE_CONNECTION":     "sync",
	"SEARCH_ENGINE":        "database",
	"SESSION_DRIVER":       "memory",
	"SMS_SENDER":           "log",
	"WORKFLOW_STORE":       "memory",
}

// New returns a client for the application with a refreshed database.
func New(t testing.TB, with ...laraveltest.Option) *laraveltest.Client {
	base := []laraveltest.Option{laraveltest.Env(env), laraveltest.RefreshDatabase}

	return laraveltest.New(t, bootstrap.Options(), append(base, with...)...)
}
