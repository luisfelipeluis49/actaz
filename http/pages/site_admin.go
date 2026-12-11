package pages

import "github.com/luisfelipeluis49/actaz/support/sitetheme"

// SiteIdentityProps is the `identity` prop of `Erp/Adm/SiteIdentity`: every
// setting of the identity document, with the defaults the page shows.
type SiteIdentityProps struct {
	ResponsibleName               *string `json:"responsible_name"`
	Registrations                 any     `json:"registrations"`
	RevocationEmail               *string `json:"revocation_email"`
	RevocationPhone               *string `json:"revocation_phone"`
	WebsiteAssistantEnabled       bool    `json:"website_assistant_enabled"`
	TransferBasisConfirmedOn      *string `json:"transfer_basis_confirmed_on"`
	TransferMechanism             *string `json:"transfer_mechanism"`
	TransferDestinationCountries  string  `json:"transfer_destination_countries"`
	TransferSettingsRevision      uint64  `json:"transfer_settings_revision"`
	ErpAIEnabled                  bool    `json:"erp_ai_enabled"`
	ErpAIConfirmedOn              *string `json:"erp_ai_confirmed_on"`
	ErpAIAutoRunReadOnly          bool    `json:"erp_ai_auto_run_read_only"`
	ErpAIAutoRunConfirmedOn       *string `json:"erp_ai_auto_run_confirmed_on"`
	MicrosoftConnectorEnabled     bool    `json:"microsoft_connector_enabled"`
	MicrosoftConnectorConfirmedOn *string `json:"microsoft_connector_confirmed_on"`
	MicrosoftConnectorRevision    uint64  `json:"microsoft_connector_revision"`
	AIMaxTier                     string  `json:"ai_max_tier"`
	AIMonthlyTokenBudget          *uint64 `json:"ai_monthly_token_budget"`
	AIClassifierEnabled           bool    `json:"ai_classifier_enabled"`
	AILimitsConfirmedOn           *string `json:"ai_limits_confirmed_on"`
	AIMonthlyTokensUsed           int64   `json:"ai_monthly_tokens_used"`
}

// SiteIdentityAdmin is the props of `Erp/Adm/SiteIdentity`.
type SiteIdentityAdmin struct {
	FirmName        string                     `json:"firm_name"`
	FirmID          int64                      `json:"firm_id"`
	Identity        SiteIdentityProps          `json:"identity"`
	Theme           sitetheme.Resolved         `json:"theme"`
	ThemePresets    []sitetheme.PalettePreset  `json:"theme_presets"`
	FontPairPresets []sitetheme.FontPairPreset `json:"font_pair_presets"`
}

// Component is the page file under resources/js/pages.
func (SiteIdentityAdmin) Component() string { return "Erp/Adm/SiteIdentity" }
