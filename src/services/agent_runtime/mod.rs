//! ERP Agent Runtime (#52, ADR 0048).
//!
//! Keeps `src/services/agents/` as the data-agnostic LLM provider layer while providing
//! firm-gated, tenant-isolated, sealed-case-safe parallel agent orchestration.

pub mod case_context;
pub mod clock;
pub mod proposals;
pub mod registry;
pub mod rotation;
pub mod runner;
pub mod tools;
pub mod workflows;

pub use case_context::{
    CaseAccess, CasePickerItem, PortalVisibleCase, PortalVisibleDeadline, PortalVisibleDocumentRequest,
    PortalVisibleMovement, SEALED_PLACEHOLDER, list_visible_cases_for_picker, load_portal_visible_cases_for_contact,
    resolve_case, resolve_case_for_portal,
};
pub use registry::SubagentType;
pub use rotation::{
    rotate_encrypted_fields, scrub_runs_for_case, scrub_runs_for_contact, scrub_runs_for_contact_in,
    scrub_runs_for_source, scrub_runs_for_source_in,
};
pub use runner::{
    DEFAULT_RUN_TIMEOUT, DEFAULT_TOKEN_BUDGET, MAX_CONCURRENT_SUBAGENTS, MAX_SUBTASKS, MAX_TOOL_STEPS, RuntimeBudgets,
    StoredCitations, SubtaskPlan, execute_run, execute_run_with_budgets, execute_run_with_connector,
    find_fabricated_citations,
};
pub use tools::ToolCitation;
pub use workflows::{
    DRAFT_DISCLAIMER_PREFIX, DRAFT_DISCLAIMER_PT, LEGAL_REVIEW_STATUS_PENDING, LegalWorkflowCatalogItem,
    LegalWorkflowKey, LegalWorkflowSpec, PROMPT_VERSION_V1, ensure_draft_disclaimer, legal_workflow_catalog,
    workflow_spec_from_opt,
};

use std::sync::Arc;

use crate::config::services::Gemini;
use crate::models::Firm;
use crate::services::agents::LlmProvider;

/// Container-bound optional provider override for deterministic tests with a scripted `LlmProvider`.
#[derive(Clone, Default)]
pub struct RuntimeLlmOverride(pub Option<Arc<dyn LlmProvider>>);

/// Shared gate predicate for "IA no ERP": requires `GEMINI_API_KEY`, `GEMINI_PAID_SERVICES=true`,
/// and explicit firm administrator confirmation with ANPD transfer settings.
pub fn effective_erp_ai_enabled(gemini: &Gemini, firm: Option<&Firm>) -> bool {
    gemini.is_configured()
        && firm.is_some_and(|firm| {
            firm.public_site_identity
                .as_ref()
                .is_some_and(|identity| identity.erp_ai_is_enabled())
        })
}
