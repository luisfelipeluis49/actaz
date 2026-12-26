use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::support::lenient_encrypted::LenientEncrypted;

pub const SOURCE_VAULT_DOCUMENT: &str = "vault_document";
pub const SOURCE_LEGAL_CASE: &str = "legal_case";
pub const SOURCE_PUBLICATION: &str = "publication";
pub const SOURCE_FIRM_MEMORY: &str = "firm_memory";

/// Encrypted text chunk with a pgvector embedding for firm-scoped RAG (#56, ADR 0049).
#[model]
pub struct RagChunk {
    pub id: i64,
    pub firm_id: i64,
    pub source_type: String,
    pub source_id: i64,
    pub chunk_index: i32,
    pub legal_case_id: Option<i64>,
    pub embedding_model: String,
    pub embedding_dimensions: i32,
    pub content_hash: String,
    #[serde(skip)]
    pub content_encrypted: LenientEncrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Removes what was indexed from one source of the firm.
pub async fn purge_source(firm_id: i64, source_type: &str, source_id: i64) -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = {source_type} AND source_id = {source_id}"
    )
    .delete()
    .await
}
