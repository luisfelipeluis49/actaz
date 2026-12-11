// Package config holds the ActaZ settings that the framework's own sections
// do not cover, loaded from the environment with safe defaults.
//
// The framework owns app, database and session settings (APP_*, DATABASE_URL,
// SESSION_*); this package owns the rest of the Rust src/config contract.
package config

import (
	"strings"

	fw "go.laravel.com/config"
)

// DefaultFirmSlug is the firm that public routes fall back to in local and
// testing environments, as in src/config/site.rs.
const DefaultFirmSlug = "gammaro-goncalves"

// Settings is every ActaZ-specific setting, read once while the application boots.
type Settings struct {
	DefaultFirmSlug   string
	Site              Site
	Sentry            Sentry
	Microsoft         Microsoft
	Gemini            Gemini
	TJSPCalendar      TJSPCalendar
	Djen              Djen
	Domicilio         Domicilio
	CRMConflicts      CRMConflicts
	WhatsApp          WhatsApp
	Signatures        Signatures
	ProcessMonitoring ProcessMonitoring
}

// Load reads Settings from env. Secrets default to empty, so an unconfigured
// provider is reported as unavailable instead of being called.
func Load(env *fw.Env) Settings {
	return Settings{
		DefaultFirmSlug:   strings.TrimSpace(env.String("ACTAZ_DEFAULT_FIRM_SLUG", DefaultFirmSlug)),
		Site:              loadSite(env),
		Sentry:            Sentry{DSN: env.String("SENTRY_DSN", "")},
		Microsoft:         loadMicrosoft(env),
		Gemini:            loadGemini(env),
		TJSPCalendar:      loadTJSPCalendar(env),
		Djen:              loadDjen(env),
		Domicilio:         loadDomicilio(env),
		CRMConflicts:      CRMConflicts{MaxCandidates: env.Int("CRM_CONFLICT_MAX_CANDIDATES", 10_000)},
		WhatsApp:          loadWhatsApp(env),
		Signatures:        loadSignatures(env),
		ProcessMonitoring: loadProcessMonitoring(env),
	}
}

// Sentry configures error reporting.
type Sentry struct {
	DSN string
}

// configured reports whether value holds anything but whitespace.
func configured(value string) bool {
	return strings.TrimSpace(value) != ""
}

// orDefault returns value trimmed, or fallback when it is blank.
func orDefault(value, fallback string) string {
	if value = strings.TrimSpace(value); value != "" {
		return value
	}

	return fallback
}

// trimmed returns the non-blank, trimmed items of values.
func trimmed(values []string) []string {
	items := []string{}
	for _, value := range values {
		if value = strings.TrimSpace(value); value != "" {
			items = append(items, value)
		}
	}

	return items
}

// equalFold compares value, trimmed, with want ignoring case.
func equalFold(value, want string) bool {
	return strings.EqualFold(strings.TrimSpace(value), want)
}
