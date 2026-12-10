//! PII redaction gate in front of every LLM provider (#213, ADR 0075).
//!
//! The gate replaces Brazilian identifiers (CPF, CNPJ, OAB, CNJ number, e-mail, phone) with numbered
//! placeholders before a request leaves for the provider and restores them in what comes back. The
//! placeholder map is built per call from the real text, is never stored or logged, and has no `Debug`
//! or `Serialize` implementation so it cannot leak by accident.

pub mod factory;
mod json;
mod map;
pub mod provider;
mod recognizers;
mod request;

pub use map::{Kind, PlaceholderMap, redact, restore};
pub use provider::RedactingProvider;
