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

// OabRegistration is one OAB number a firm publishes on its site.
type OabRegistration struct {
	Number string `json:"number"`
	State  string `json:"state"`
}

// SiteIdentity holds the published identity of a firm. Only the keys the
// seeder writes are modelled; the Rust reader fills the rest with defaults.
type SiteIdentity struct {
	ResponsibleName *string           `json:"responsible_name"`
	Registrations   []OabRegistration `json:"registrations"`
	RevocationEmail *string           `json:"revocation_email"`
	RevocationPhone *string           `json:"revocation_phone"`
}

// Firm is a tenant: a law firm. The fields json-serialized are the ones the
// shared `firm` prop carries; the other columns keep their database defaults.
type Firm struct {
	ID                         int64                  `json:"id"`
	Name                       string                 `json:"name"`
	Slug                       string                 `json:"slug"`
	Domain                     *string                `json:"domain"`
	OabRegistration            *string                `json:"oab_registration"`
	Address                    *string                `json:"address"`
	Phone                      *string                `json:"phone"`
	WhatsappNumber             *string                `json:"whatsapp_number"`
	FaqItems                   db.JSON[[]FaqItem]     `json:"faq_items" db:",default"`
	PublicSiteIdentity         *db.JSON[SiteIdentity] `json:"-"`
	CrmAutoDistributionEnabled bool                   `json:"crm_auto_distribution_enabled" db:",default"`
	CreatedAt                  time.Time              `json:"created_at"`
	UpdatedAt                  time.Time              `json:"updated_at"`
}
