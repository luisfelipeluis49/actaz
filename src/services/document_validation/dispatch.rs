use super::*;
use crate::events::DocumentValidationRequested;

pub(super) fn content_part_for_document(mime_type: &str, bytes: &[u8]) -> Option<ContentPart> {
    if bytes.is_empty() || bytes.len() > DEFAULT_MAX_INLINE_BYTES {
        return None;
    }
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    if mime_type == "application/pdf" {
        Some(ContentPart::Document {
            mime_type: mime_type.to_string(),
            data,
        })
    } else if mime_type.starts_with("image/") {
        Some(ContentPart::Image {
            mime_type: mime_type.to_string(),
            data,
        })
    } else {
        None
    }
}

pub(super) const SEALED_CASE_MESSAGE: &str =
    "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.";
const AI_DISABLED_MESSAGE: &str = "Sem verificação automática: a IA não está disponível. Confira o documento.";

/// Single entry point for document validation (#60).
///
/// Enforces policy, case visibility, sealed-case exclusion, and the firm AI gate (`effective_erp_ai_enabled`).
/// Dispatches `ValidateDocumentRequirement` when AI is enabled and the case is unsealed.
pub async fn validate(
    user: &User,
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
) -> laravel::Result<ValidateDispatchOutcome> {
    user.authorize(DocumentRequirementPolicy::validate, requirement).await?;
    ensure_document_usable(requirement, vault_document)?;

    if vault_document.confidentiality_level == crate::models::LEVEL_SIGILOSO {
        record_non_ai_result_opt(
            requirement,
            vault_document.id,
            Some(user.id),
            "sealed",
            "requer_atencao",
            true,
            "Documento sigiloso: não é enviado ao provedor de IA.",
        )
        .await?;
        return Ok(ValidateDispatchOutcome::Sealed);
    }

    let access = resolve_case(user, requirement.firm_id, requirement.legal_case_id).await?;
    if let Some(outcome) = reject_sealed_case(requirement, vault_document.id, Some(user.id), access).await? {
        return Ok(outcome);
    }
    dispatch_if_ai_enabled(requirement, vault_document.id, Some(user.id)).await
}

/// Dispatches `ValidateDocumentRequirement` for a portal-originated upload (no staff `User`).
pub async fn validate_from_portal(
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
) -> laravel::Result<ValidateDispatchOutcome> {
    ensure_document_usable(requirement, vault_document)?;

    let access = resolve_case_for_portal(requirement.firm_id, requirement.legal_case_id).await?;
    if let Some(outcome) = reject_sealed_case(requirement, vault_document.id, None, access).await? {
        return Ok(outcome);
    }
    dispatch_if_ai_enabled(requirement, vault_document.id, None).await
}

/// Aborts with 404 unless the Vault document is live and belongs to the requirement's firm and case.
fn ensure_document_usable(requirement: &DocumentRequirement, vault_document: &VaultDocument) -> laravel::Result<()> {
    if vault_document.firm_id != requirement.firm_id
        || vault_document.deleted_at.is_some()
        || vault_document.erased_at.is_some()
        || vault_document
            .legal_case_id
            .is_some_and(|case_id| case_id != requirement.legal_case_id)
    {
        return Err(laravel::abort(404));
    }
    Ok(())
}

/// Aborts for a missing case; records a sealed result and returns `Sealed` for a sealed one.
async fn reject_sealed_case(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    requested_by_id: Option<i64>,
    access: CaseAccess,
) -> laravel::Result<Option<ValidateDispatchOutcome>> {
    match access {
        CaseAccess::NotFound => Err(laravel::abort(404)),
        CaseAccess::Open(_) => Ok(None),
        CaseAccess::Sealed { .. } => {
            record_non_ai_result_opt(
                requirement,
                vault_document_id,
                requested_by_id,
                "sealed",
                "requer_atencao",
                true,
                SEALED_CASE_MESSAGE,
            )
            .await?;
            Ok(Some(ValidateDispatchOutcome::Sealed))
        }
    }
}

/// Applies the firm AI gate, then marks the requirement `em_validacao` and queues the job.
async fn dispatch_if_ai_enabled(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    user_id: Option<i64>,
) -> laravel::Result<ValidateDispatchOutcome> {
    let firm = Firm::find(requirement.firm_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let config = laravel::config();
    if !effective_erp_ai_enabled(config.section::<Gemini>(), Some(&firm)) {
        record_non_ai_result_opt(
            requirement,
            vault_document_id,
            user_id,
            "manual",
            "recebido",
            true,
            AI_DISABLED_MESSAGE,
        )
        .await?;
        return Ok(ValidateDispatchOutcome::Manual);
    }

    update!(requirement {
        vault_document_id: Some(vault_document_id),
        status: "em_validacao".to_string(),
        manual_validation: false,
    })
    .await?;

    request_validation(requirement, vault_document_id, user_id).await?;
    Ok(ValidateDispatchOutcome::Queued)
}

/// The listener of this event queues the job.
async fn request_validation(
    requirement: &DocumentRequirement,
    vault_document_id: i64,
    user_id: Option<i64>,
) -> laravel::Result<()> {
    DocumentValidationRequested {
        firm_id: requirement.firm_id,
        user_id,
        requirement_id: requirement.id,
        vault_document_id,
    }
    .dispatch()
    .await
}

/// A validation result to persist together with the requirement status change.
pub(super) struct NewResult {
    pub vault_document_id: i64,
    pub requested_by_id: Option<i64>,
    pub next_status: &'static str,
    pub manual_validation: bool,
    pub eval: DeterministicEvaluation,
    pub meta: ResultMeta,
}

/// Provider metadata stored with an AI-produced result; all `None` for non-AI results.
#[derive(Default)]
pub(super) struct ResultMeta {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub finish_reason: Option<String>,
    pub request_id: Option<String>,
    pub tokens: [Option<i64>; 4],
}

impl ResultMeta {
    pub(super) fn from_completion(completion: AgentCompletion) -> Self {
        let tokens = completion.usage.map_or([None; 4], |u| {
            [u.input_tokens, u.output_tokens, u.thought_tokens, u.total_tokens].map(|v| v.map(|v| v as i64))
        });
        Self {
            provider: Some(completion.provider),
            model: Some(completion.model),
            finish_reason: completion.finish_reason,
            request_id: completion.request_id,
            tokens,
        }
    }
}

impl NewResult {
    fn non_ai(
        vault_document_id: i64,
        requested_by_id: Option<i64>,
        outcome: &'static str,
        next_status: &'static str,
        manual_validation: bool,
        message: &str,
    ) -> Self {
        let indeterminate = || "indeterminado".to_string();
        Self {
            vault_document_id,
            requested_by_id,
            next_status,
            manual_validation,
            eval: DeterministicEvaluation {
                outcome,
                detected_kind: indeterminate(),
                kind_matches: None,
                legibility: indeterminate(),
                detected_issue_date: None,
                detected_expiry_date: None,
                age_days: None,
                within_max_age: None,
                holder_name_matches: indeterminate(),
                completeness: indeterminate(),
                confidence: indeterminate(),
                issues: vec![message.to_string()],
                summary: message.to_string(),
            },
            meta: ResultMeta::default(),
        }
    }
}

/// Updates the requirement and appends the result in one transaction.
/// With `only_if_current`, nothing is written unless the requirement still awaits this document.
pub(super) async fn record_result(
    requirement: &mut DocumentRequirement,
    result: NewResult,
    only_if_current: bool,
) -> laravel::Result<()> {
    let firm_id = requirement.firm_id;
    let requirement_id = requirement.id;
    let vault_document_id = result.vault_document_id;

    db::transaction(async |tx| {
        if only_if_current && !lock_is_current(tx, firm_id, requirement_id, vault_document_id).await? {
            return Ok(());
        }
        update!(requirement {
            vault_document_id: Some(vault_document_id),
            status: result.next_status.to_string(),
            manual_validation: result.manual_validation,
        })
        .await?;
        insert_result(firm_id, requirement_id, result).await
    })
    .await
}

async fn insert_result(firm_id: i64, requirement_id: i64, result: NewResult) -> laravel::Result<()> {
    let (vault_document_id, requested_by_id) = (result.vault_document_id, result.requested_by_id);
    let (eval, meta) = (result.eval, result.meta);
    let issues_encrypted = crypt::encrypt_string(&serde_json::to_string(&eval.issues)?)?;
    let summary_encrypted = crypt::encrypt_string(&eval.summary)?;
    let [input_tokens, output_tokens, thought_tokens, total_tokens] = meta.tokens;

    create!(DocumentValidationResult {
        firm_id: firm_id,
        requirement_id: requirement_id,
        vault_document_id: vault_document_id,
        requested_by_id: requested_by_id,
        outcome: eval.outcome.to_string(),
        detected_kind: eval.detected_kind,
        kind_matches: eval.kind_matches,
        legibility: eval.legibility,
        detected_issue_date: eval.detected_issue_date,
        detected_expiry_date: eval.detected_expiry_date,
        age_days: eval.age_days,
        within_max_age: eval.within_max_age,
        holder_name_matches: eval.holder_name_matches,
        completeness: eval.completeness,
        confidence: eval.confidence,
        issues_json_encrypted: issues_encrypted,
        summary_encrypted: Some(summary_encrypted),
        provider: meta.provider,
        model: meta.model,
        finish_reason: meta.finish_reason,
        input_tokens: input_tokens,
        output_tokens: output_tokens,
        thought_tokens: thought_tokens,
        total_tokens: total_tokens,
        request_id: meta.request_id,
    })
    .await?;
    Ok(())
}

async fn record_non_ai_result_opt(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    requested_by_id: Option<i64>,
    outcome: &'static str,
    next_status: &'static str,
    manual_validation: bool,
    message: &str,
) -> laravel::Result<()> {
    let result = NewResult::non_ai(
        vault_document_id,
        requested_by_id,
        outcome,
        next_status,
        manual_validation,
        message,
    );
    record_result(requirement, result, false).await
}

#[derive(db::FromRow)]
struct LockedRequirementState {
    pub(super) status: String,
    pub(super) vault_document_id: Option<i64>,
}

pub(super) async fn lock_is_current(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    requirement_id: i64,
    expected_vault_document_id: i64,
) -> laravel::Result<bool> {
    let row: Option<LockedRequirementState> = tx
        .query(
            "SELECT status, vault_document_id
             FROM document_requirements
             WHERE firm_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(requirement_id)
        .select_one_as()
        .await?;
    Ok(row.is_some_and(|r| r.status == "em_validacao" && r.vault_document_id == Some(expected_vault_document_id)))
}

/// Fallback when AI gate is disabled or API key is missing at job execution time.
pub async fn fallback_manual_if_pending(
    user_id: Option<i64>,
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
) -> laravel::Result<()> {
    record_non_ai_result_if_current(
        requirement,
        vault_document_id,
        user_id,
        "manual",
        "recebido",
        true,
        AI_DISABLED_MESSAGE,
    )
    .await
}

/// Marks the requirement `requer_atencao` if the Vault document row itself is missing when the job runs.
pub async fn mark_missing_document_if_pending(
    firm_id: i64,
    requirement_id: i64,
    vault_document_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        if !lock_is_current(tx, firm_id, requirement_id, vault_document_id).await? {
            return Ok(());
        }
        tx.query(
            "UPDATE document_requirements
             SET status = 'requer_atencao', manual_validation = FALSE, updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(requirement_id)
        .update()
        .await?;
        Ok(())
    })
    .await
}

pub(super) async fn record_non_ai_result_if_current(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    requested_by_id: Option<i64>,
    outcome: &'static str,
    next_status: &'static str,
    manual_validation: bool,
    message: &str,
) -> laravel::Result<()> {
    let result = NewResult::non_ai(
        vault_document_id,
        requested_by_id,
        outcome,
        next_status,
        manual_validation,
        message,
    );
    record_result(requirement, result, true).await
}
