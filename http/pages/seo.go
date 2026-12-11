package pages

import (
	"encoding/json"
	"strconv"
	"strings"

	"github.com/luisfelipeluis49/actaz/models"
)

// DefaultFirmName names the firm when no firm resolves, as in site.rs.
const DefaultFirmName = "Gammaro & Gonçalves Advogados"

// DefaultShortName is the firm name in page titles when no firm resolves.
const DefaultShortName = "Gammaro & Gonçalves"

// NewSiteSEO builds the SEO metadata of a public page at path for firm (nil
// when none resolves). appURL is the canonical origin used when the firm has no
// trusted domain; an invalid origin leaves canonicalUrl out.
func NewSiteSEO(firm *models.Firm, appURL, path string) SiteSEO {
	name, origin := DefaultFirmName, canonicalOrigin(appURL)
	service := legalService{Context: "https://schema.org", Type: "LegalService"}

	if firm != nil {
		name, origin = firm.Name, firmOrigin(firm, origin)
		fillContact(&service, firm)
	}

	service.Name = name
	seo := SiteSEO{FirmName: name}

	if origin != "" {
		service.URL, seo.CanonicalURL = origin+"/", origin+path
	}

	seo.JSONLD = jsonLD(service)

	return seo
}

// firmOrigin is the firm's own domain when it is a trusted one, else fallback.
func firmOrigin(firm *models.Firm, fallback string) string {
	if firm.Domain != nil && trustedDomain(*firm.Domain) {
		return "https://" + *firm.Domain
	}

	return fallback
}

// fillContact adds the telephone and address the firm made public.
func fillContact(service *legalService, firm *models.Firm) {
	service.Telephone = publicValue(firm.Phone, isPublicPhone)

	if address := publicValue(firm.Address, isPublicMetadata); address != "" {
		service.Address = &postalAddress{Type: "PostalAddress", StreetAddress: address}
	}
}

// canonicalOrigin returns appURL without a trailing slash when it is a plain
// http(s) origin with a trusted host and an optional valid port, else "".
func canonicalOrigin(appURL string) string {
	origin := strings.TrimSuffix(appURL, "/")
	scheme, authority, found := strings.Cut(origin, "://")

	if !found || (scheme != "http" && scheme != "https") {
		return ""
	}

	host, port, hasPort := strings.Cut(authority, ":")
	if !trustedDomain(host) || (hasPort && !validPort(port)) {
		return ""
	}

	return origin
}

func validPort(port string) bool {
	number, err := strconv.ParseUint(port, 10, 16)

	return err == nil && number > 0
}

// trustedDomain is the DNS-label check of is_trusted_domain: letters, digits
// and inner hyphens, labels up to 63 bytes, 253 in all.
func trustedDomain(domain string) bool {
	if domain == "" || len(domain) > 253 {
		return false
	}

	for _, label := range strings.Split(domain, ".") {
		if !trustedLabel(label) {
			return false
		}
	}

	return true
}

func trustedLabel(label string) bool {
	if label == "" || len(label) > 63 || label[0] == '-' || label[len(label)-1] == '-' {
		return false
	}

	for _, char := range []byte(label) {
		alnum := char >= '0' && char <= '9' || char >= 'a' && char <= 'z' || char >= 'A' && char <= 'Z'
		if !alnum && char != '-' {
			return false
		}
	}

	return true
}

// publicValue returns *value when it passes ok, else "".
func publicValue(value *string, ok func(string) bool) string {
	if value != nil && ok(*value) {
		return *value
	}

	return ""
}

// isPublicMetadata rejects empty values, placeholders and values with no digit but zero.
func isPublicMetadata(value string) bool {
	value = strings.TrimSpace(value)
	lower := strings.ToLower(value)

	if value == "" || strings.Contains(lower, "placeholder") || strings.Contains(lower, "confirmar") {
		return false
	}

	return hasNonZeroDigit(value)
}

func hasNonZeroDigit(value string) bool {
	for _, char := range value {
		if char >= '1' && char <= '9' {
			return true
		}
	}

	return false
}

// isPublicPhone also rejects numbers made only of zeros or ending in 00000000.
func isPublicPhone(value string) bool {
	if !isPublicMetadata(value) {
		return false
	}

	var digits strings.Builder
	for _, char := range value {
		if char >= '0' && char <= '9' {
			digits.WriteRune(char)
		}
	}

	all := digits.String()

	return all != "" && strings.Trim(all, "0") != "" && !strings.HasSuffix(all, "00000000")
}

// jsonLD encodes service for a <script type="application/ld+json"> element.
// json.Marshal already escapes <, > and & as <, > and &, so a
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
	Context   string         `json:"@context"`
	Type      string         `json:"@type"`
	Name      string         `json:"name"`
	URL       string         `json:"url,omitempty"`
	Telephone string         `json:"telephone,omitempty"`
	Address   *postalAddress `json:"address,omitempty"`
}

type postalAddress struct {
	Type          string `json:"@type"`
	StreetAddress string `json:"streetAddress"`
}
