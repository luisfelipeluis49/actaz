// Package tests builds the application under test.
package tests

import (
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/bootstrap"
)

// env overrides the environment so tests never reach a provider or a queue.
var env = map[string]string{
	"APP_ENV":           "testing",
	"OTEL_SDK_DISABLED": "true",
}

// New returns a client for the application with a refreshed database.
func New(t testing.TB, with ...laraveltest.Option) *laraveltest.Client {
	base := []laraveltest.Option{laraveltest.Env(env), laraveltest.RefreshDatabase}

	return laraveltest.New(t, bootstrap.Options(), append(base, with...)...)
}
