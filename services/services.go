// Package services wires the dependencies that handlers and jobs share.
package services

import (
	"context"

	laravel "go.laravel.com"
	fw "go.laravel.com/config"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	docvalprovider "github.com/luisfelipeluis49/actaz/support/docvalidation/provider"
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
}

// New builds Services once, while the application boots.
func New(env *fw.Env, _ *laravel.App) Services {
	return Services{Settings: appconfig.Load(env), SiteCapturer: siteintake.Unavailable{}}
}

// From returns the Services of the application that serves ctx.
func From(ctx context.Context) *Services {
	return laravel.ServicesOf[*Services](ctx)
}
