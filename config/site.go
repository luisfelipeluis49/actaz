package config

import (
	"strings"

	fw "go.laravel.com/config"
)

// Site holds the public website settings.
type Site struct {
	// DefaultFirmFallback lets a public request whose host names no firm fall
	// back to DefaultFirmSlug. It is on only for APP_ENV local and testing
	// (src/config/site.rs), and read apart from the framework's App.Env so a
	// test can exercise the production rule on a testing database.
	DefaultFirmFallback bool
}

func loadSite(env *fw.Env) Site {
	name := strings.ToLower(strings.TrimSpace(env.String("APP_ENV", "production")))

	return Site{DefaultFirmFallback: name == "local" || name == "testing"}
}
