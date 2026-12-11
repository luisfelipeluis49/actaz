package config

import (
	fw "go.laravel.com/config"
)

// TJSPCalendar is the TJSP holiday and suspension feed (#25). Off by default.
type TJSPCalendar struct {
	ImportEnabled  bool
	Municipalities []string
}

func loadTJSPCalendar(env *fw.Env) TJSPCalendar {
	municipalities := trimmed(env.List("TJSP_CALENDAR_MUNICIPALITIES"))
	if len(municipalities) == 0 {
		// WHY São Paulo: this is the TJSP feed (São Paulo state court) and Rust defaults to its capital.
		municipalities = []string{"São Paulo"}
	}

	return TJSPCalendar{
		ImportEnabled:  env.Bool("TJSP_CALENDAR_IMPORT_ENABLED", false),
		Municipalities: municipalities,
	}
}

// Djen is the DJEN publication import (#27, ADR 0013, ADR 0016).
type Djen struct {
	ImportEnabled         bool
	BaseURL               string
	FreshnessEnabled      bool
	FreshnessBusinessDays int
	CadernoEnabled        bool
}

func loadDjen(env *fw.Env) Djen {
	return Djen{
		ImportEnabled:         env.Bool("DJEN_IMPORT_ENABLED", true),
		BaseURL:               env.String("DJEN_BASE_URL", "https://comunicaapi.pje.jus.br/api/v1"),
		FreshnessEnabled:      env.Bool("DJEN_FRESHNESS_ENABLED", false),
		FreshnessBusinessDays: env.Int("DJEN_FRESHNESS_BUSINESS_DAYS", 2),
		CadernoEnabled:        env.Bool("DJEN_CADERNO_ENABLED", false),
	}
}

// Domicilio is the Domicílio Judicial Eletrônico integration (#82, ADR 0020). Off by default.
type Domicilio struct {
	SyncEnabled bool
	BaseURL     string
	TokenURL    string
}

func loadDomicilio(env *fw.Env) Domicilio {
	return Domicilio{
		SyncEnabled: env.Bool("DOMICILIO_SYNC_ENABLED", false),
		BaseURL:     env.String("DOMICILIO_BASE_URL", "https://gateway.cloud.pje.jus.br/domicilio-eletronico"),
		TokenURL: env.String(
			"DOMICILIO_TOKEN_URL",
			"https://sso.cloud.pje.jus.br/auth/realms/pje/protocol/openid-connect/token",
		),
	}
}
