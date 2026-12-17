package feature_test

import (
	"testing"

	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTheApiReportsLaravelsVersion(t *testing.T) {
	t.Parallel()

	tests.New(t).Get("/api/version").AssertOK().AssertExactJSON(map[string]any{"laravel": laravel.Version})
}
