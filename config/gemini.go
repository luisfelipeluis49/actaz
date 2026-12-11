package config

import (
	fw "go.laravel.com/config"
)

// Model defaults, as in src/config/services.rs.
const (
	DefaultFastModel      = "gemini-3.5-flash-lite"
	DefaultBalancedModel  = "gemini-3.8-flash"
	DefaultReasoningModel = "gemini-3.8-flash"
	DefaultEmbeddingModel = "gemini-embedding-001"
)

// Gemini is the Google AI Studio provider behind the website assistant (ADR 0010).
type Gemini struct {
	APIKey         string
	PaidServices   bool
	ChatModels     []string
	FastModel      string
	BalancedModel  string
	ReasoningModel string
	EmbeddingModel string
}

func loadGemini(env *fw.Env) Gemini {
	return Gemini{
		APIKey:         env.String("GEMINI_API_KEY", ""),
		PaidServices:   env.Bool("GEMINI_PAID_SERVICES", false),
		ChatModels:     trimmed(env.List("GEMINI_CHAT_MODELS")),
		FastModel:      orDefault(env.String("GEMINI_FAST_MODEL", ""), DefaultFastModel),
		BalancedModel:  orDefault(env.String("GEMINI_BALANCED_MODEL", ""), DefaultBalancedModel),
		ReasoningModel: orDefault(env.String("GEMINI_REASONING_MODEL", ""), DefaultReasoningModel),
		EmbeddingModel: orDefault(env.String("GEMINI_EMBEDDING_MODEL", ""), DefaultEmbeddingModel),
	}
}

// IsConfigured reports whether provider calls are allowed: the paid terms are
// confirmed and a key is present. A blank key keeps every test off the network.
func (g Gemini) IsConfigured() bool {
	return g.PaidServices && configured(g.APIKey)
}
