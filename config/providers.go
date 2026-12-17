package config

import (
	fw "go.laravel.com/config"
)

// Microsoft is the Entra ID app registration for the OneDrive and SharePoint connectors (ADR 0053).
type Microsoft struct {
	ClientID     string
	ClientSecret string
	Tenant       string
}

// DefaultMicrosoftTenant is used when MICROSOFT_TENANT is blank.
const DefaultMicrosoftTenant = "organizations"

func loadMicrosoft(env *fw.Env) Microsoft {
	return Microsoft{
		ClientID:     env.String("MICROSOFT_CLIENT_ID", ""),
		ClientSecret: env.String("MICROSOFT_CLIENT_SECRET", ""),
		Tenant:       orDefault(env.String("MICROSOFT_TENANT", ""), DefaultMicrosoftTenant),
	}
}

// IsConfigured reports whether both the client id and the secret are set.
func (m Microsoft) IsConfigured() bool {
	return configured(m.ClientID) && configured(m.ClientSecret)
}

// WhatsApp is the Meta WhatsApp Business Platform configuration (ADR 0057, ADR 0060).
type WhatsApp struct {
	Provider     string
	AppSecret    string
	VerifyToken  string
	GraphBaseURL string
}

func loadWhatsApp(env *fw.Env) WhatsApp {
	return WhatsApp{
		// WHY fake: a missing setting must never send real messages; only "meta" goes live.
		Provider:     env.String("WHATSAPP_PROVIDER", "fake"),
		AppSecret:    env.String("WHATSAPP_APP_SECRET", ""),
		VerifyToken:  env.String("WHATSAPP_VERIFY_TOKEN", ""),
		GraphBaseURL: env.String("WHATSAPP_GRAPH_BASE_URL", "https://graph.facebook.com/v21.0"),
	}
}

// IsMetaProvider reports whether live Cloud API calls are on.
func (w WhatsApp) IsMetaProvider() bool {
	return equalFold(w.Provider, "meta")
}

// Signatures is the hosted electronic-signature provider (#67, ADR 0068).
type Signatures struct {
	ZapSignAPIToken string
	ZapSignBaseURL  string
	AppURL          string
}

func loadSignatures(env *fw.Env) Signatures {
	return Signatures{
		ZapSignAPIToken: env.String("ZAPSIGN_API_TOKEN", ""),
		ZapSignBaseURL:  env.String("ZAPSIGN_BASE_URL", "https://api.zapsign.com.br"),
		AppURL:          env.String("APP_URL", "http://localhost:8000"),
	}
}

// IsConfigured reports whether the provider token is set.
func (s Signatures) IsConfigured() bool {
	return configured(s.ZapSignAPIToken)
}

// ProcessMonitoring is the court-movement aggregator (#70, ADR 0073).
type ProcessMonitoring struct {
	JuditAPIKey  string
	JuditBaseURL string
}

func loadProcessMonitoring(env *fw.Env) ProcessMonitoring {
	return ProcessMonitoring{
		JuditAPIKey:  env.String("JUDIT_API_KEY", ""),
		JuditBaseURL: env.String("JUDIT_REQUESTS_BASE_URL", "https://requests.prod.judit.io"),
	}
}

// IsConfigured reports whether the API key is set.
func (p ProcessMonitoring) IsConfigured() bool {
	return configured(p.JuditAPIKey)
}

// CRMConflicts bounds firm-scoped CRM conflict screening, which fails closed above it.
type CRMConflicts struct {
	MaxCandidates int
}
