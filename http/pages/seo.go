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
	service := legalService{Context: "https://schema.org", Type: "LegalService", Name: firmName}
	seo := SiteSEO{FirmName: firmName}

	if origin != "" {
		service.URL = origin + "/"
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

// jsonLD encodes service for a <script type="application/ld+json"> element.
// json.Marshal already escapes <, > and & as \u003c, \u003e and \u0026, so a
// firm name cannot close the element; TestTheJSONLDCannotCloseItsScriptElement pins it.
func jsonLD(service legalService) string {
	encoded, err := json.Marshal(service)
	if err != nil {
		return "{}"
	}

	return string(encoded)
}

// legalService is the schema.org LegalService of a firm.
type legalService struct {
	Context string `json:"@context"`
	Type    string `json:"@type"`
	Name    string `json:"name"`
	URL     string `json:"url,omitempty"`
}
