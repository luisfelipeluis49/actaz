// Package agentbridge adapts the redacting agents.Provider to the provider
// interfaces of the website assistant and of document validation. Both
// callers hold a provider obtained from services/piiredaction, so what they
// send is always redacted first (ADR 0075).
package agentbridge
