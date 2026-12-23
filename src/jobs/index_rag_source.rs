use laravel::queue::{Queueable, job};

use crate::config::services::Gemini;
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_PUBLICATION, SOURCE_VAULT_DOCUMENT};
use crate::services::agents::DEFAULT_EMBEDDING_DIMENSIONS;
use crate::services::rag;

/// Indexes or re-indexes a single firm-scoped RAG source when AI is enabled (#56).
#[derive(Queueable)]
pub struct IndexRagSource {
    pub firm_id: i64,
    pub source_type: String,
    pub source_id: i64,
}

#[job(name = "app::jobs::index_rag_source::IndexRagSource")]
impl IndexRagSource {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = laravel::config();
        let gemini = config.section::<Gemini>();
        if !rag::is_ai_enabled(gemini, self.firm_id).await {
            return Ok(());
        }
        let Some((provider, model)) = rag::gemini_provider_from_env() else {
            return Ok(());
        };
        let dims = DEFAULT_EMBEDDING_DIMENSIONS;

        match self.source_type.as_str() {
            SOURCE_VAULT_DOCUMENT => {
                rag::index_vault_document(self.firm_id, self.source_id, provider.as_ref(), &model, dims).await?;
            }
            SOURCE_LEGAL_CASE => {
                rag::index_legal_case(self.firm_id, self.source_id, provider.as_ref(), &model, dims).await?;
            }
            SOURCE_PUBLICATION => {
                rag::index_publication(self.firm_id, self.source_id, provider.as_ref(), &model, dims).await?;
            }
            SOURCE_FIRM_MEMORY => {
                rag::index_firm_memory(self.firm_id, self.source_id, provider.as_ref(), &model, dims).await?;
            }
            _ => {}
        }

        Ok(())
    }
}
