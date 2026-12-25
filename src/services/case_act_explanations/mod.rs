//! Plain-language client explanations of case acts with deterministic numeric-fact guard (#220, ADR 0082).

pub mod eligibility;
pub mod generate;
pub mod guard;
pub mod lifecycle;
pub mod workflow;

pub use eligibility::{
    BackfillDecision, EligibleCase, load_source_facts, skip_if_initial_backfill, text_may_leave,
    verify_case_eligibility,
};
pub use generate::{GenerateDraftInput, generate_draft};
pub use guard::{GuardVerdict, StructuredActFacts, infer_act_kind, static_fallback_explanation, verify_numeric_facts};
pub use lifecycle::{
    ExportedCaseActExplanation, export_for_contact, hide_after_client_change, merge_contact_in, pseudonymize_member_in,
    revoke_for_sealed_case, rotate_encrypted_fields, scrub_for_contact, scrub_for_contact_in,
    withdraw_moved_publication,
};
pub use workflow::{ApproveExplanationInput, approve_explanation, reject_explanation};
