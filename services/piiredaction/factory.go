package piiredaction

import (
	"strings"

	"github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/services/agents"
)

// This file is the only place a production Gemini provider is built, and it is
// always wrapped (ADR 0075). TestGeminiProviderIsBuiltOnlyInTheRedactingFactory
// fails the build if agents.NewGeminiProvider is called anywhere else.

// Resolve wraps a test override when one is injected, otherwise the configured
// Gemini provider. It returns nil when neither exists.
func Resolve(override agents.Provider, settings config.Gemini, transport agents.Transport) agents.Provider {
	if override != nil {
		return Wrap(override)
	}

	return Gemini(settings, transport)
}

// Gemini builds the configured provider, wrapped, or nil when no API key is set.
func Gemini(settings config.Gemini, transport agents.Transport) agents.Provider {
	key := strings.TrimSpace(settings.APIKey)
	if key == "" {
		return nil
	}
	models := [3]string{settings.FastModel, settings.BalancedModel, settings.ReasoningModel}

	return Wrap(agents.NewGeminiProvider(key, models, settings.ChatModels, settings.EmbeddingModel, transport))
}

// FromEnvironment builds the provider for settings with the live transport
// (or the fail-closed one under test) and returns the embedding model name.
func FromEnvironment(settings config.Gemini, testing bool) (agents.Provider, string) {
	if !settings.IsConfigured() {
		return nil, ""
	}
	var transport agents.Transport = agents.HTTPTransport{}
	if testing {
		transport = agents.NoNetworkTransport{}
	}
	provider := Gemini(settings, transport)
	if provider == nil {
		return nil, ""
	}

	return provider, settings.EmbeddingModel
}
