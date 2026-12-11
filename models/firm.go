package models

import (
	"time"

	"go.laravel.com/db"
)

// FaqItem is one question of a firm's public FAQ.
type FaqItem struct {
	Question string `json:"question"`
	Answer   string `json:"answer"`
}

// Firm is a tenant: a law firm. The fields json-serialized are the ones the
// shared `firm` prop carries; the other columns keep their database defaults.
type Firm struct {
	ID                         int64                        `json:"id"`
	Name                       string                       `json:"name"`
	Slug                       string                       `json:"slug"`
	Domain                     *string                      `json:"domain"`
	OabRegistration            *string                      `json:"oab_registration"`
	Address                    *string                      `json:"address"`
	Phone                      *string                      `json:"phone"`
	WhatsappNumber             *string                      `json:"whatsapp_number"`
	FaqItems                   db.JSON[[]FaqItem]           `json:"faq_items" db:",default"`
	PublicSiteIdentity         *db.JSON[PublicSiteIdentity] `json:"-"`
	CrmAutoDistributionEnabled bool                         `json:"crm_auto_distribution_enabled" db:",default"`
	CreatedAt                  time.Time                    `json:"created_at"`
	UpdatedAt                  time.Time                    `json:"updated_at"`
}

// SiteIdentity returns the firm's identity document, or the empty one.
func (f Firm) SiteIdentity() PublicSiteIdentity {
	if f.PublicSiteIdentity == nil {
		return PublicSiteIdentity{Registrations: []OabRegistration{}}
	}

	identity := f.PublicSiteIdentity.V
	if identity.Registrations == nil {
		identity.Registrations = []OabRegistration{}
	}

	return identity
}

// PublishedSiteIdentity returns the identity only when it is complete.
func (f Firm) PublishedSiteIdentity() (PublicSiteIdentity, bool) {
	identity := f.SiteIdentity()

	return identity, identity.Published()
}
