// Package services wires the dependencies that handlers and jobs share.
package services

import (
	"context"

	laravel "go.laravel.com"
	fw "go.laravel.com/config"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/services/agentbridge"
	"github.com/luisfelipeluis49/actaz/services/piiredaction"
	docvalprovider "github.com/luisfelipeluis49/actaz/support/docvalidation/provider"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/support/portalmail"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
	"github.com/luisfelipeluis49/actaz/support/signingapi"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
	"github.com/luisfelipeluis49/actaz/support/siteintake"
)

// Services holds the application's shared, goroutine-safe dependencies.
type Services struct {
	// Settings are the ActaZ settings read from the environment.
	Settings appconfig.Settings
	// SiteCapturer stores a public website submission in the CRM. It starts
	// as siteintake.Unavailable; the CRM wave sets the real pipeline here.
	// A test replaces it on the services of the client it builds.
	SiteCapturer siteintake.Capturer
	// SiteAssistant answers the website chat. Nil until the AGENTS wave sets
	// the Gemini provider; the chat then reports "not configured".
	SiteAssistant siteassistant.Provider
	// DocumentValidator completes multimodal client document checks. Nil until
	// the AGENTS wave wires Gemini or a test installs a scripted provider.
	DocumentValidator docvalprovider.Provider
	// DomicilioAPI talks to CNJ Domicílio Judicial Eletrônico (swapped in tests).
	DomicilioAPI domicilioapi.API
	// ProcessDataSource fetches court movements for monitored cases (nil when unconfigured).
	ProcessDataSource processmonitoringapi.Source
	// PortalMailer sends client-portal login and document-request emails (swapped in tests).
	PortalMailer portalmail.Mailer
	// Signer sends approved Vault PDFs for electronic signature (nil when unconfigured, swapped in tests).
	Signer signingapi.Signer
}

// New builds Services once, while the application boots.
func New(env *fw.Env, _ *laravel.App) Services {
	cfg := appconfig.Load(env)
	var processSource processmonitoringapi.Source
	if cfg.ProcessMonitoring.IsConfigured() {
		processSource = processmonitoringapi.NewJuditSource(cfg.ProcessMonitoring.JuditBaseURL, cfg.ProcessMonitoring.JuditAPIKey)
	}

	services := Services{
		Settings:          cfg,
		SiteCapturer:      siteintake.Unavailable{},
		DomicilioAPI:      domicilioapi.NewClient(cfg.Domicilio.BaseURL, cfg.Domicilio.TokenURL),
		ProcessDataSource: processSource,
		PortalMailer:      portalmail.DefaultMailer{},
		Signer:            signingapi.NewConfiguredSigner(cfg.Signatures),
	}
	wireLLM(&services, env)

	return services
}

// wireLLM installs the redacting Gemini provider on the website assistant and
// document validation. Under test they stay nil: a test installs a scripted
// provider, so no test can reach the network by accident (the Rust app used a
// fail-closed transport there).
func wireLLM(services *Services, env *fw.Env) {
	if env.String("APP_ENV", "") == "testing" {
		return
	}
	if provider, _ := piiredaction.FromEnvironment(services.Settings.Gemini, false); provider != nil {
		services.SiteAssistant = agentbridge.SiteAssistant{Provider: provider}
		services.DocumentValidator = agentbridge.DocumentValidator{Provider: provider}
	}
}

// From returns the Services of the application that serves ctx.
func From(ctx context.Context) *Services {
	return laravel.ServicesOf[*Services](ctx)
}
