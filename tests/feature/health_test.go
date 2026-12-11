package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTheHealthRouteAnswersOK(t *testing.T) {
	client := tests.New(t)

	client.Get("/up").AssertOK()
}
