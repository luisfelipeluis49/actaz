pub mod chunk;
pub mod extract;
mod pdf_text;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use serde::Serialize;

use crate::config::services::Gemini;
use crate::models::firm_memory::{SCOPE_FIRM, STATUS_APPROVED};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_PUBLICATION, SOURCE_VAULT_DOCUMENT};
use crate::models::{
    FirmMemory, FirmMemoryPolicy, FirmUser, LegalCase, LegalCasePolicy, Publication, User, VaultDocument,
    VaultDocumentPolicy,
};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, DEFAULT_EMBEDDING_DIMENSIONS,
    EmbeddingPurpose, EmbeddingRequest, LlmProvider, MessageRole, ModelTier,
};
use crate::services::vault;
use crate::support::lenient_encrypted::LenientEncrypted;

pub mod jobs;
mod maintenance;
mod search;
mod sources;
mod transcribe;

pub use crate::models::rag_chunk::purge_source;
pub use maintenance::*;
pub use search::*;
pub use sources::*;
pub use transcribe::*;

pub const DEFAULT_SEARCH_LIMIT: usize = 10;

pub const MAX_SEARCH_LIMIT: usize = 50;

/// Checks whether ERP AI features (including RAG indexing and search) are enabled for a firm.
/// Uses the same effective predicate as the agent runtime (`GEMINI_API_KEY`, `GEMINI_PAID_SERVICES`,
/// and the firm's "IA no ERP" opt-in).
pub async fn is_ai_enabled(gemini: &Gemini, firm_id: i64) -> bool {
    if !gemini.is_configured() {
        return false;
    }
    let Ok(Some(firm)) = crate::models::Firm::find(firm_id).await else {
        return false;
    };
    crate::services::agent_runtime::effective_erp_ai_enabled(gemini, Some(&firm))
}

/// The wrapped (redacting) Gemini provider from config, plus the embedding model name (ADR 0075).
pub fn gemini_provider_from_env() -> Option<(Arc<dyn LlmProvider>, String)> {
    crate::services::pii_redaction::factory::gemini_from_env()
}

#[derive(Clone, Debug, Default)]
pub struct SearchFilters {
    pub legal_case_id: Option<i64>,
    pub source_types: Vec<String>,
    pub limit: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchHit {
    pub chunk_id: i64,
    pub source_type: String,
    pub source_id: i64,
    pub chunk_index: i32,
    pub legal_case_id: Option<i64>,
    pub title: String,
    pub snippet: String,
    pub distance: f64,
}

#[derive(FromRow)]
struct RawChunkRow {
    id: i64,
    source_type: String,
    source_id: i64,
    chunk_index: i32,
    legal_case_id: Option<i64>,
    content_encrypted: LenientEncrypted<String>,
    distance: f64,
}

impl RawChunkRow {
    /// The text of the chunk. One that no key opens is left out of the results: they go to the AI, and the document it
    /// comes from is still in its own list (#519).
    fn text(&self) -> Option<String> {
        self.content_encrypted
            .read("rag_chunks", self.id)
            .ok()
            .flatten()
            .cloned()
    }
}

pub fn default_dimensions() -> u16 {
    DEFAULT_EMBEDDING_DIMENSIONS
}

pub fn is_valid_scope(scope: &str) -> bool {
    matches!(scope, SCOPE_FIRM | crate::models::firm_memory::SCOPE_PERSONAL)
}
