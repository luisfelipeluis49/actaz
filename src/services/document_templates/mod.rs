//! Document templates and the clause library (#66, ADR 0066).
//!
//! - [`grammar`]: the merge-field grammar, parsed and rendered in bounded single passes.
//! - [`fields`]: the fixed merge-field catalogue and the visibility-gated resolver.
//! - [`versioning`]: immutable clause and template versions, publication, and revision guards.
//! - [`generation`]: idempotent drafts that enter the Vault as `rascunho`.
//! - `draft_pdf`: the page layout of a draft, rendered by [`crate::services::pdf`].
//! - [`key_rotation`]: re-encrypts the field values of drafts after an `APP_KEY` change.
//! - [`starter`]: neutral starter clauses and templates, marked "revisar antes do uso".

mod draft_pdf;
pub mod fields;
pub mod generation;
pub mod grammar;
pub mod key_rotation;
pub mod starter;
pub mod subject;
pub mod versioning;
