//! Background job for validating a required client document via `LlmProvider` (#60, ADR 0054).

use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::Gemini;
use crate::models::{DocumentRequirement, Firm, User, VaultDocument};
use crate::services::agent_runtime::{RuntimeLlmOverride, effective_erp_ai_enabled};
use crate::services::agents::gemini::{GeminiProvider, GeminiTransport};
use crate::services::document_validation;
use crate::services::retention;

#[derive(Queueable)]
pub struct ValidateDocumentRequirement {
    pub firm_id: i64,
    pub user_id: Option<i64>,
    pub requirement_id: i64,
    pub vault_document_id: i64,
}

#[job(name = "document_validation.run", tries = 1, timeout = 2.minutes())]
impl ValidateDocumentRequirement {
    pub async fn handle(
        self,
        gemini: Section<Gemini>,
        transport: Inject<dyn GeminiTransport>,
        override_provider: Inject<RuntimeLlmOverride>,
    ) -> laravel::Result<()> {
        let Some(firm) = Firm::find(self.firm_id).await? else {
            return Ok(());
        };
        let user = match self.user_id {
            Some(uid) => match User::find(uid).await? {
                Some(u) => Some(u),
                None => {
                    document_validation::mark_missing_document_if_pending(
                        self.firm_id,
                        self.requirement_id,
                        self.vault_document_id,
                    )
                    .await?;
                    return Ok(());
                }
            },
            None => None,
        };
        let Some(mut requirement) = DocumentRequirement::query()
            .filter(DocumentRequirement::firm_id.eq(self.firm_id) & DocumentRequirement::id.eq(self.requirement_id))
            .first()
            .await?
        else {
            return Ok(());
        };
        let Some(vault_document) = VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(self.firm_id) & VaultDocument::id.eq(self.vault_document_id))
            .first()
            .await?
        else {
            document_validation::mark_missing_document_if_pending(
                self.firm_id,
                self.requirement_id,
                self.vault_document_id,
            )
            .await?;
            return Ok(());
        };

        if !effective_erp_ai_enabled(&gemini, Some(&firm)) {
            document_validation::fallback_manual_if_pending(self.user_id, &mut requirement, self.vault_document_id)
                .await?;
            return Ok(());
        }

        let today = retention::today()?;

        if let Some(provider) = &override_provider.0 {
            Box::pin(document_validation::execute_validation(
                provider.as_ref(),
                user.as_ref(),
                &mut requirement,
                &vault_document,
                today,
            ))
            .await?;
            return Ok(());
        }

        let Some(api_key) = gemini.api_key.clone() else {
            document_validation::fallback_manual_if_pending(self.user_id, &mut requirement, self.vault_document_id)
                .await?;
            return Ok(());
        };
        let provider = GeminiProvider::with_transport(
            api_key,
            [gemini.fast_model(), gemini.balanced_model(), gemini.reasoning_model()],
            gemini.fallback_models(),
            gemini.embedding_model(),
            transport.into(),
        );
        Box::pin(document_validation::execute_validation(
            &provider,
            user.as_ref(),
            &mut requirement,
            &vault_document,
            today,
        ))
        .await?;
        Ok(())
    }
}
