package pages

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
)

func TestTheJSONLDCannotCloseItsScriptElement(t *testing.T) {
	seo := NewSiteSEO(&models.Firm{Name: "Firm </script><b>&"}, "https://example.com", "/")

	if strings.ContainsAny(seo.JSONLD, "<>&") || !strings.Contains(seo.JSONLD, `\u003c/script\u003e`) {
		t.Fatalf("jsonLd = %s", seo.JSONLD)
	}
}

func TestCanonicalOrigin(t *testing.T) {
	cases := map[string]string{
		"https://example.com":      "https://example.com",
		"https://example.com/":     "https://example.com",
		"http://localhost:8000":    "http://localhost:8000",
		"not a url":                "",
		"https://example.com/app":  "",
		"https://user@example.com": "",
		"ftp://example.com":        "",
		"":                         "",
	}

	for input, want := range cases {
		if got := canonicalOrigin(input); got != want {
			t.Errorf("canonicalOrigin(%q) = %q, want %q", input, got, want)
		}
	}
}

// Rust: json_ld_escapes_html_significant_characters.
func TestJSONLDEscapesHTMLSignificantCharacters(t *testing.T) {
	seo := NewSiteSEO(&models.Firm{Name: "Firm <script>&"}, "https://example.com", "/")

	if !strings.Contains(seo.JSONLD, `\u003cscript\u003e\u0026`) || strings.Contains(seo.JSONLD, "<") {
		t.Fatalf("jsonLd = %s", seo.JSONLD)
	}
}

// Rust: placeholder_phone_numbers_are_not_public_metadata.
func TestPlaceholderPhoneNumbersAreNotPublicMetadata(t *testing.T) {
	if isPublicPhone("+55 11 0000-0000") || isPublicPhone("placeholder") || !isPublicPhone("+55 11 98765-4321") {
		t.Fatal("public phone rule wrong")
	}
}

func TestAFirmDomainIsTheCanonicalOriginOnlyWhenTrusted(t *testing.T) {
	domain, bad := "escritorio.example.test", "evil.com/path"

	if got := NewSiteSEO(&models.Firm{Name: "F", Domain: &domain}, "http://localhost:8000", "/x").CanonicalURL; got != "https://escritorio.example.test/x" {
		t.Fatalf("canonical = %q", got)
	}

	if got := NewSiteSEO(&models.Firm{Name: "F", Domain: &bad}, "http://localhost:8000", "/x").CanonicalURL; got != "http://localhost:8000/x" {
		t.Fatalf("canonical = %q", got)
	}
}
