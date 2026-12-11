package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/tests"
)

func seoApp(t *testing.T) *laraveltest.Client {
	t.Helper()

	return tests.New(t, laraveltest.Env(map[string]string{"APP_URL": "http://localhost:8000"}))
}

func TestPublicSitemapListsCanonicalSitePagesAndPracticeAreas(t *testing.T) {
	t.Parallel()

	response := seoApp(t).Get("/sitemap.xml")
	response.AssertOK().AssertHeader("Content-Type", "application/xml; charset=utf-8")

	for _, want := range []string{"http://localhost:8000/", "/privacidade", "/atuacao/direito-tributario"} {
		if !strings.Contains(response.Body, want) {
			t.Fatalf("the sitemap lacks %q:\n%s", want, response.Body)
		}
	}
}

func TestRobotsPointsToTheSitemapAndExcludesPrivateAreas(t *testing.T) {
	t.Parallel()

	response := seoApp(t).Get("/robots.txt")
	response.AssertOK().AssertHeader("Content-Type", "text/plain; charset=utf-8")

	for _, want := range []string{"Sitemap: http://localhost:8000/sitemap.xml", "Disallow: /login", "Disallow: /erp", "Disallow: /adm"} {
		if !strings.Contains(response.Body, want) {
			t.Fatalf("robots.txt lacks %q:\n%s", want, response.Body)
		}
	}
}

// The Rust test grepped the HTML for the \/-escaped URL; the Go page object
// escapes differently, so the canonical URL is asserted on the seo prop and
// the structured data on the page body.
func TestPublicSitePagesReceiveCanonicalAndStructuredMetadata(t *testing.T) {
	t.Parallel()

	response := seoApp(t).Get("/atuacao/direito-tributario")

	response.AssertOK().AssertInertia("Site/PracticeArea").
		AssertProp("seo.canonicalUrl", "http://localhost:8000/atuacao/direito-tributario")

	if !strings.Contains(response.Body, "LegalService") {
		t.Fatal("the page carries no LegalService structured data")
	}
}
