// Package piiredaction is the PII redaction gate in front of every LLM
// provider (#213, ADR 0075).
//
// The gate replaces Brazilian identifiers (CPF, CNPJ, OAB, CNJ number, e-mail,
// phone) with numbered placeholders before a request leaves for the provider
// and restores them in what comes back. The placeholder map is built per call
// from the real text, is never stored or logged, and has no String, Format,
// Clone or JSON method so it cannot leak by accident.
package piiredaction
