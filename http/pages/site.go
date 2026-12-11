package pages

// SiteSEO is the `seo` prop of the public pages.
type SiteSEO struct {
	CanonicalURL string `json:"canonicalUrl,omitempty"`
	FirmName     string `json:"firmName"`
	JSONLD       string `json:"jsonLd"`
}

// PublicIdentity is the responsible lawyer shown in the site footer.
type PublicIdentity struct {
	Name          string   `json:"name"`
	Registrations []string `json:"registrations"`
}

// SiteTheme is the firm's resolved theme. The page props carry null until the
// theme tables are ported, and the frontend falls back to its built-in theme.
type SiteTheme struct{}

// Home is the props of `Site/Home` (resources/js/pages/Site/Home.tsx).
type Home struct {
	SEO            SiteSEO         `json:"seo"`
	PublicIdentity *PublicIdentity `json:"publicIdentity"`
	SiteTheme      *SiteTheme      `json:"siteTheme"`
}

// Component is the page file under resources/js/pages.
func (Home) Component() string { return "Site/Home" }
