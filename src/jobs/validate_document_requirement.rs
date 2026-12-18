//! Background job for validating a required client document via `LlmProvider` (#60, ADR 0054).

use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::Gemini;
use crate::models::{DocumentRequirement, Firm, User, VaultDocument};
use crate::services::agent_runtime::{RuntimeLlmOverride, effective_erp_ai_enabled};
use crate::services::agents::gemini::GeminiTransport;
use crate::services::document_validation;
use crate::services::pii_redaction::factory;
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
        let Some(ValidationInputs {
            firm,
            user,
            mut requirement,
            vault_document,
        }) = self.load_inputs().await?
        else {
            return Ok(());
        };

        if !effective_erp_ai_enabled(&gemini, Some(&firm)) {
            document_validation::fallback_manual_if_pending(self.user_id, &mut requirement, self.vault_document_id)
                .await?;
            return Ok(());
        }

        let today = retention::today()?;

        let Some(provider) = factory::resolve(override_provider.0.as_ref(), &gemini, transport.into()) else {
            document_validation::fallback_manual_if_pending(self.user_id, &mut requirement, self.vault_document_id)
                .await?;
            return Ok(());
        };
        Box::pin(document_validation::execute_validation(
            provider.as_ref(),
            user.as_ref(),
            &mut requirement,
            &vault_document,
            today,
        ))
        .await?;
        Ok(())
    }
}

/// Rows loaded for one validation run.
struct ValidationInputs {
    firm: Firm,
    user: Option<User>,
    requirement: DocumentRequirement,
    vault_document: VaultDocument,
}

impl ValidateDocumentRequirement {
    /// `None` means there is nothing to validate; a vanished acting user or document marks the requirement missing first.
    async fn load_inputs(&self) -> laravel::Result<Option<ValidationInputs>> {
        let Some(firm) = Firm::find(self.firm_id).await? else {
            return Ok(None);
        };
        let user = match self.user_id {
            Some(uid) => match User::find(uid).await? {
                Some(u) => Some(u),
                None => {
                    self.mark_missing().await?;
                    return Ok(None);
                }
            },
            None => None,
        };
        let Some(requirement) = DocumentRequirement::query()
            .filter(DocumentRequirement::firm_id.eq(self.firm_id) & DocumentRequirement::id.eq(self.requirement_id))
            .first()
            .await?
        else {
            return Ok(None);
        };
        let Some(vault_document) = VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(self.firm_id) & VaultDocument::id.eq(self.vault_document_id))
            .first()
            .await?
        else {
            self.mark_missing().await?;
            return Ok(None);
        };
        Ok(Some(ValidationInputs {
            firm,
            user,
            requirement,
            vault_document,
        }))
    }

    async fn mark_missing(&self) -> laravel::Result<()> {
        document_validation::mark_missing_document_if_pending(
            self.firm_id,
            self.requirement_id,
            self.vault_document_id,
        )
        .await?;
        Ok(())
    }
}
