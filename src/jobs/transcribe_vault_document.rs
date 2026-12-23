use laravel::queue::{Queueable, job};

use crate::config::services::Gemini;
use crate::services::agents::DEFAULT_EMBEDDING_DIMENSIONS;
use crate::services::rag;

/// Transcribes/OCRs an active, unsealed Vault document via `LlmProvider` and indexes it for RAG (#57).
#[derive(Queueable)]
pub struct TranscribeVaultDocument {
    pub firm_id: i64,
    pub document_id: i64,
}

#[job(name = "app::jobs::transcribe_vault_document::TranscribeVaultDocument")]
impl TranscribeVaultDocument {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = laravel::config();
        let gemini = config.section::<Gemini>();
        if !rag::is_ai_enabled(gemini, self.firm_id).await {
            return Ok(());
        }
        let Some((provider, model)) = rag::gemini_provider_from_env() else {
            return Ok(());
        };

        if Box::pin(rag::transcribe_vault_document(
            self.firm_id,
            self.document_id,
            provider.as_ref(),
        ))
        .await?
        {
            Box::pin(rag::index_vault_document(
                self.firm_id,
                self.document_id,
                provider.as_ref(),
                &model,
                DEFAULT_EMBEDDING_DIMENSIONS,
            ))
            .await?;
        }

        Ok(())
    }
}
