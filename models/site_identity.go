package models

import "strings"

// DefaultWebsiteTransferDestination is shown until the firm saves its own.
const DefaultWebsiteTransferDestination = "Estados Unidos e demais países onde o Google mantém infraestrutura"

// TransferMechanismANPD is the only international-transfer mechanism offered.
const TransferMechanismANPD = "anpd_standard_contractual_clauses"

// OabRegistration is one OAB number a firm publishes on its site.
type OabRegistration struct {
	Number string `json:"number"`
	State  string `json:"state"`
}

// PublicSiteIdentity is the explicitly published settings of a firm, stored as
// the `firms.public_site_identity` document. Every key of the Rust struct is
// modelled, because a save rewrites the whole document: leaving one out would
// erase the assistant opt-in, the transfer basis or the AI limits.
type PublicSiteIdentity struct {
	ResponsibleName               *string           `json:"responsible_name"`
	Registrations                 []OabRegistration `json:"registrations"`
	RevocationEmail               *string           `json:"revocation_email"`
	RevocationPhone               *string           `json:"revocation_phone"`
	WebsiteAssistantEnabled       bool              `json:"website_assistant_enabled"`
	TransferBasisConfirmedOn      *string           `json:"transfer_basis_confirmed_on"`
	TransferBasisConfirmedBy      *int64            `json:"transfer_basis_confirmed_by"`
	TransferMechanism             *string           `json:"transfer_mechanism"`
	TransferDestinationCountries  *string           `json:"transfer_destination_countries"`
	TransferSettingsRevision      uint64            `json:"transfer_settings_revision"`
	ErpAIEnabled                  bool              `json:"erp_ai_enabled"`
	ErpAIConfirmedOn              *string           `json:"erp_ai_confirmed_on"`
	ErpAIConfirmedBy              *int64            `json:"erp_ai_confirmed_by"`
	ErpAIAutoRunReadOnly          bool              `json:"erp_ai_auto_run_read_only"`
	ErpAIAutoRunConfirmedOn       *string           `json:"erp_ai_auto_run_confirmed_on"`
	ErpAIAutoRunConfirmedBy       *int64            `json:"erp_ai_auto_run_confirmed_by"`
	MicrosoftConnectorEnabled     bool              `json:"microsoft_connector_enabled"`
	MicrosoftConnectorConfirmedOn *string           `json:"microsoft_connector_confirmed_on"`
	MicrosoftConnectorConfirmedBy *int64            `json:"microsoft_connector_confirmed_by"`
	MicrosoftConnectorRevision    uint64            `json:"microsoft_connector_revision"`
	AIMaxTier                     *string           `json:"ai_max_tier"`
	AIMonthlyTokenBudget          *uint64           `json:"ai_monthly_token_budget"`
	AIClassifierEnabled           bool              `json:"ai_classifier_enabled"`
	AILimitsConfirmedOn           *string           `json:"ai_limits_confirmed_on"`
	AILimitsConfirmedBy           *int64            `json:"ai_limits_confirmed_by"`
}

// filled reports whether value holds something besides whitespace.
func filled(value *string) bool { return value != nil && strings.TrimSpace(*value) != "" }

// WebsiteAssistantIsEnabled is true only when the opt-in carries its whole
// evidence: the confirmation date and user, the mechanism and the destination.
func (i PublicSiteIdentity) WebsiteAssistantIsEnabled() bool {
	return i.WebsiteAssistantEnabled && filled(i.TransferBasisConfirmedOn) &&
		i.TransferBasisConfirmedBy != nil && *i.TransferBasisConfirmedBy > 0 &&
		i.TransferMechanism != nil && filled(i.TransferDestinationCountries)
}

// ErpAIIsEnabled is true when ERP AI is opted in with ANPD transfer evidence.
func (i PublicSiteIdentity) ErpAIIsEnabled() bool {
	return i.ErpAIEnabled && filled(i.ErpAIConfirmedOn) &&
		i.ErpAIConfirmedBy != nil && *i.ErpAIConfirmedBy > 0 &&
		i.TransferMechanism != nil && filled(i.TransferDestinationCountries)
}

// EffectiveAIMaxTier returns the configured max tier or "reasoning" by default.
func (i PublicSiteIdentity) EffectiveAIMaxTier() string {
	if filled(i.AIMaxTier) {
		return strings.TrimSpace(*i.AIMaxTier)
	}

	return "reasoning"
}

// Missing lists what the firm still has to fill before its intake opens.
func (i PublicSiteIdentity) Missing() []string {
	missing := []string{}

	if i.ResponsibleName == nil || *i.ResponsibleName == "" {
		missing = append(missing, "responsible_name")
	}

	if len(i.Registrations) == 0 {
		missing = append(missing, "registrations")
	}

	noEmail := i.RevocationEmail == nil || *i.RevocationEmail == ""
	if noEmail && (i.RevocationPhone == nil || *i.RevocationPhone == "") {
		missing = append(missing, "revocation_contact")
	}

	return missing
}

// Published is true when nothing is missing.
func (i PublicSiteIdentity) Published() bool { return len(i.Missing()) == 0 }
