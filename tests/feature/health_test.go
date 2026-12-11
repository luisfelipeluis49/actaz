package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTheFrameworkHealthRouteAnswersOK(t *testing.T) {
	client := tests.New(t)

	client.Get("/up").AssertOK()
}

func TestTheAPIHealthRouteReportsOK(t *testing.T) {
	client := tests.New(t)

	client.GetJSON("/api/health").AssertOK().AssertJSON(map[string]string{"status": "ok"})
}
