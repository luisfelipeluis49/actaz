//! Document templates and the clause library (#66, ADR 0066).
//!
//! - [`grammar`]: the merge-field grammar, parsed and rendered in bounded single passes.
//! - [`fields`]: the fixed merge-field catalogue and the visibility-gated resolver.
//! - [`versioning`]: immutable clause and template versions, publication, and revision guards.
//! - [`generation`]: idempotent drafts that enter the Vault as `rascunho`.
//! - [`pdf`]: the deterministic PDF writer used for drafts.
//! - [`starter`]: neutral starter clauses and templates, marked "revisar antes do uso".

pub mod fields;
pub mod generation;
pub mod grammar;
pub mod pdf;
pub mod starter;
pub mod versioning;
