package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestFilesInPublicAreServedUnchanged(t *testing.T) {
	client := tests.New(t)

	client.Get("/favicon.ico").
		AssertOK().
		AssertHeader("X-Content-Type-Options", "nosniff")
}

func TestAnUnknownPathIsA404(t *testing.T) {
	client := tests.New(t)

	client.Get("/build/assets/missing.js").AssertNotFound()
}

func TestPagesCarryTheSecurityHeadersAndARequestID(t *testing.T) {
	client := tests.New(t)

	client.Get("/").
		AssertOK().
		AssertHeader("X-Frame-Options", "SAMEORIGIN").
		AssertHeader("X-Content-Type-Options", "nosniff").
		AssertHeaderPresent("X-Request-Id")
}
