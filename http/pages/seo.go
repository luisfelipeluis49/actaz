package pages

import (
	"encoding/json"
	"net/url"
	"strings"
)

// DefaultFirmName names the firm when no firm resolves, as in site.rs.
const DefaultFirmName = "Gammaro & Gonçalves Advogados"

// DefaultShortName is the firm name in page titles when no firm resolves.
const DefaultShortName = "Gammaro & Gonçalves"

// NewSiteSEO builds the SEO metadata of a public page at path. appURL is the
// canonical origin; an invalid origin leaves canonicalUrl out.
func NewSiteSEO(firmName, appURL, path string) SiteSEO {
	origin := canonicalOrigin(appURL)
	service := map[string]any{"@context": "https://schema.org", "@type": "LegalService", "name": firmName}
	seo := SiteSEO{FirmName: firmName}

	if origin != "" {
		service["url"] = origin + "/"
		seo.CanonicalURL = origin + path
	}

	seo.JSONLD = jsonLD(service)

	return seo
}

// canonicalOrigin returns appURL without a trailing slash when it is a plain
// http(s) origin, and "" otherwise.
func canonicalOrigin(appURL string) string {
	origin := strings.TrimSuffix(appURL, "/")
	parsed, err := url.Parse(origin)
	if err != nil || parsed.Host == "" || parsed.Path != "" || parsed.User != nil {
		return ""
	}

	if parsed.Scheme != "http" && parsed.Scheme != "https" {
		return ""
	}

	return origin
}

// jsonLD encodes service for a <script type="application/ld+json"> element,
// escaping the characters that could close the element, like site.rs does.
func jsonLD(service map[string]any) string {
	encoded, err := json.Marshal(service)
	if err != nil {
		return "{}"
	}

	return strings.NewReplacer("<", `<`, ">", `>`, "&", `&`).Replace(string(encoded))
}
