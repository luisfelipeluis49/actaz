package pages

import "github.com/luisfelipeluis49/actaz/support/sitetheme"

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

// SitePage is the props every public page shares: `seo`, `publicIdentity`
// (null while the firm has not published its identity) and `siteTheme`.
type SitePage struct {
	SEO            SiteSEO            `json:"seo"`
	PublicIdentity *PublicIdentity    `json:"publicIdentity"`
	SiteTheme      sitetheme.Resolved `json:"siteTheme"`

	component string
}

// NewSitePage builds a public page rendered by the given component.
func NewSitePage(component string, seo SiteSEO, identity *PublicIdentity, theme sitetheme.Resolved) SitePage {
	return SitePage{SEO: seo, PublicIdentity: identity, SiteTheme: theme, component: component}
}

// Component is the page file under resources/js/pages.
func (p SitePage) Component() string { return p.component }

// PracticeAreaPage is the props of `Site/PracticeArea`.
type PracticeAreaPage struct {
	SitePage
	Slug  string `json:"slug"`
	Title string `json:"title"`
}

// PrivacyController is the data controller named by the privacy notice.
type PrivacyController struct {
	Name                   string  `json:"name"`
	Email                  *string `json:"email"`
	Phone                  *string `json:"phone"`
	UsesInstitutionalEmail bool    `json:"uses_institutional_email"`
}

// PrivacyDPO is the firm's data protection officer, when recorded.
type PrivacyDPO struct {
	Name  *string `json:"name"`
	Email *string `json:"email"`
	Phone *string `json:"phone"`
}

// AssistantTransfer is the international-transfer disclosure of the assistant.
type AssistantTransfer struct {
	Mechanism          *string `json:"mechanism"`
	DestinationCountry *string `json:"destination_countries"`
}

// PrivacyPage is the props of `Site/Privacy`.
type PrivacyPage struct {
	SitePage
	Controller        *PrivacyController `json:"controller"`
	DPO               *PrivacyDPO        `json:"dpo"`
	AssistantEnabled  bool               `json:"assistantEnabled"`
	AssistantTransfer *AssistantTransfer `json:"assistantTransfer"`
}
