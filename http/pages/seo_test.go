package pages

import (
	"strings"
	"testing"
)

func TestTheJSONLDCannotCloseItsScriptElement(t *testing.T) {
	seo := NewSiteSEO("Firm </script><b>&", "https://example.com", "/")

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
