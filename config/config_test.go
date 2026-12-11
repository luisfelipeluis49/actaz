package config_test

import (
	"testing"

	fw "go.laravel.com/config"

	appconfig "github.com/luisfelipeluis49/actaz/config"
)

func load(vars map[string]string) appconfig.Settings {
	return appconfig.Load(fw.NewEnv(vars))
}

func TestAnEmptyEnvironmentGivesTheRustDefaults(t *testing.T) {
	s := load(nil)

	if s.DefaultFirmSlug != "gammaro-goncalves" || s.Microsoft.Tenant != "organizations" {
		t.Fatalf("defaults = %q, %q", s.DefaultFirmSlug, s.Microsoft.Tenant)
	}

	if s.WhatsApp.Provider != "fake" || s.WhatsApp.IsMetaProvider() || s.CRMConflicts.MaxCandidates != 10_000 {
		t.Fatalf("whatsapp = %+v", s.WhatsApp)
	}

	if s.Gemini.FastModel != appconfig.DefaultFastModel || s.Gemini.EmbeddingModel != "gemini-embedding-001" {
		t.Fatalf("gemini = %+v", s.Gemini)
	}
}

func TestTheScheduledImportsStartAsTheRustAppHasThem(t *testing.T) {
	s := load(nil)

	if !s.Djen.ImportEnabled || s.Djen.CadernoEnabled || s.Domicilio.SyncEnabled || s.TJSPCalendar.ImportEnabled {
		t.Fatalf("flags = %+v %+v %+v", s.Djen, s.Domicilio, s.TJSPCalendar)
	}

	if got := s.TJSPCalendar.Municipalities; len(got) != 1 || got[0] != "São Paulo" {
		t.Fatalf("municipalities = %v", got)
	}
}

func TestProvidersWithBlankKeysAreNotConfigured(t *testing.T) {
	s := load(map[string]string{
		"GEMINI_API_KEY": "", "GEMINI_PAID_SERVICES": "true", "ZAPSIGN_API_TOKEN": " ",
		"JUDIT_API_KEY": "", "MICROSOFT_CLIENT_ID": "id", "MICROSOFT_CLIENT_SECRET": "",
	})

	if s.Gemini.IsConfigured() || s.Signatures.IsConfigured() || s.ProcessMonitoring.IsConfigured() ||
		s.Microsoft.IsConfigured() {
		t.Fatalf("a provider without a key reports configured: %+v", s)
	}
}

func TestGeminiNeedsBothTheKeyAndThePaidTermsConfirmation(t *testing.T) {
	keyOnly := load(map[string]string{"GEMINI_API_KEY": "k"})
	both := load(map[string]string{"GEMINI_API_KEY": "k", "GEMINI_PAID_SERVICES": "true"})

	if keyOnly.Gemini.IsConfigured() || !both.Gemini.IsConfigured() {
		t.Fatal("Gemini must need GEMINI_PAID_SERVICES and a key")
	}
}

func TestListsAreTrimmedAndOverridesWin(t *testing.T) {
	s := load(map[string]string{
		"GEMINI_CHAT_MODELS": " a , ,b", "GEMINI_FAST_MODEL": " fast ", "ACTAZ_DEFAULT_FIRM_SLUG": " acme ",
		"DJEN_IMPORT_ENABLED": "false", "TJSP_CALENDAR_MUNICIPALITIES": "Santos, Campinas",
	})

	if len(s.Gemini.ChatModels) != 2 || s.Gemini.FastModel != "fast" || s.DefaultFirmSlug != "acme" {
		t.Fatalf("settings = %+v", s)
	}

	if s.Djen.ImportEnabled || len(s.TJSPCalendar.Municipalities) != 2 {
		t.Fatalf("settings = %+v", s)
	}
}

func TestTheTestEnvironmentLeavesEveryProviderUnconfiguredAndEveryImportOff(t *testing.T) {
	s := load(map[string]string{
		"GEMINI_API_KEY": "", "GEMINI_PAID_SERVICES": "false", "MICROSOFT_CLIENT_ID": "", "MICROSOFT_CLIENT_SECRET": "",
		"WHATSAPP_PROVIDER": "fake", "WHATSAPP_APP_SECRET": "", "ZAPSIGN_API_TOKEN": "", "JUDIT_API_KEY": "",
		"SENTRY_DSN": "", "DJEN_IMPORT_ENABLED": "false", "DJEN_FRESHNESS_ENABLED": "false",
		"DOMICILIO_SYNC_ENABLED": "false", "TJSP_CALENDAR_IMPORT_ENABLED": "false",
	})

	if s.Gemini.IsConfigured() || s.Microsoft.IsConfigured() || s.WhatsApp.IsMetaProvider() ||
		s.Signatures.IsConfigured() || s.ProcessMonitoring.IsConfigured() || s.Sentry.DSN != "" {
		t.Fatalf("a provider is configured: %+v", s)
	}

	if s.Djen.ImportEnabled || s.Djen.FreshnessEnabled || s.Domicilio.SyncEnabled || s.TJSPCalendar.ImportEnabled {
		t.Fatalf("an import is on: %+v %+v %+v", s.Djen, s.Domicilio, s.TJSPCalendar)
	}
}
