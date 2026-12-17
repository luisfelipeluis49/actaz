use super::*;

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

    if vault_document.firm_id != requirement.firm_id
        || vault_document.deleted_at.is_some()
        || vault_document.erased_at.is_some()
        || vault_document
            .legal_case_id
            .is_some_and(|case_id| case_id != requirement.legal_case_id)
    {
        return Err(laravel::abort(404));
    }

    if vault_document.confidentiality_level == crate::models::LEVEL_SIGILOSO {
        record_non_ai_result(
            requirement,
            vault_document.id,
            user.id,
            "sealed",
            "requer_atencao",
            true,
            "Documento sigiloso: não é enviado ao provedor de IA.",
        )
        .await?;
        return Ok(ValidateDispatchOutcome::Sealed);
    }

    match resolve_case(user, requirement.firm_id, requirement.legal_case_id).await? {
        CaseAccess::NotFound => return Err(laravel::abort(404)),
        CaseAccess::Sealed { .. } => {
            record_non_ai_result(
                requirement,
                vault_document.id,
                user.id,
                "sealed",
                "requer_atencao",
                true,
                "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.",
            )
            .await?;
            return Ok(ValidateDispatchOutcome::Sealed);
        }
        CaseAccess::Open(_) => {}
    }

    let firm = Firm::find(requirement.firm_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let config = laravel::config();
    let gemini = config.section::<Gemini>();
    if !effective_erp_ai_enabled(gemini, Some(&firm)) {
        record_non_ai_result(
            requirement,
            vault_document.id,
            user.id,
            "manual",
            "recebido",
            true,
            "IA no ERP desabilitada: validação manual necessária.",
        )
        .await?;
        return Ok(ValidateDispatchOutcome::Manual);
    }

    update!(requirement {
        vault_document_id: Some(vault_document.id),
        status: "em_validacao".to_string(),
        manual_validation: false,
    })
    .await?;

    laravel::queue::dispatch(crate::jobs::ValidateDocumentRequirement {
        firm_id: requirement.firm_id,
        user_id: Some(user.id),
        requirement_id: requirement.id,
        vault_document_id: vault_document.id,
    })
    .await?;

    Ok(ValidateDispatchOutcome::Queued)
}

/// Dispatches `ValidateDocumentRequirement` for a portal-originated upload (no staff `User`).
pub async fn validate_from_portal(
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
) -> laravel::Result<ValidateDispatchOutcome> {
    if vault_document.firm_id != requirement.firm_id
        || vault_document.deleted_at.is_some()
        || vault_document.erased_at.is_some()
        || vault_document
            .legal_case_id
            .is_some_and(|case_id| case_id != requirement.legal_case_id)
    {
        return Err(laravel::abort(404));
    }

    match resolve_case_for_portal(requirement.firm_id, requirement.legal_case_id).await? {
        CaseAccess::NotFound => return Err(laravel::abort(404)),
        CaseAccess::Sealed { .. } => {
            record_non_ai_result_opt(
                requirement,
                vault_document.id,
                None,
                "sealed",
                "requer_atencao",
                true,
                "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.",
            )
            .await?;
            return Ok(ValidateDispatchOutcome::Sealed);
        }
        CaseAccess::Open(_) => {}
    }

    let firm = Firm::find(requirement.firm_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let config = laravel::config();
    let gemini = config.section::<Gemini>();
    if !effective_erp_ai_enabled(gemini, Some(&firm)) {
        record_non_ai_result_opt(
            requirement,
            vault_document.id,
            None,
            "manual",
            "recebido",
            true,
            "IA no ERP desabilitada: validação manual necessária.",
        )
        .await?;
        return Ok(ValidateDispatchOutcome::Manual);
    }

    update!(requirement {
        vault_document_id: Some(vault_document.id),
        status: "em_validacao".to_string(),
        manual_validation: false,
    })
    .await?;

    laravel::queue::dispatch(crate::jobs::ValidateDocumentRequirement {
        firm_id: requirement.firm_id,
        user_id: None,
        requirement_id: requirement.id,
        vault_document_id: vault_document.id,
    })
    .await?;

    Ok(ValidateDispatchOutcome::Queued)
}

pub(super) async fn record_non_ai_result(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    requested_by_id: i64,
    outcome: &str,
    next_status: &str,
    manual_validation: bool,
    message: &str,
) -> laravel::Result<()> {
    record_non_ai_result_opt(
        requirement,
        vault_document_id,
        Some(requested_by_id),
        outcome,
        next_status,
        manual_validation,
        message,
    )
    .await
}

pub(super) async fn record_non_ai_result_opt(
    requirement: &mut DocumentRequirement,
    vault_document_id: i64,
    requested_by_id: Option<i64>,
    outcome: &str,
    next_status: &str,
    manual_validation: bool,
    message: &str,
) -> laravel::Result<()> {
    let issues_json = serde_json::to_string(&vec![message])?;
    let issues_encrypted = crypt::encrypt_string(&issues_json)?;
    let summary_encrypted = crypt::encrypt_string(message)?;
    let firm_id = requirement.firm_id;
    let requirement_id = requirement.id;

    db::transaction(async |_| {
        update!(requirement {
            vault_document_id: Some(vault_document_id),
            status: next_status.to_string(),
            manual_validation: manual_validation,
        })
        .await?;

        create!(DocumentValidationResult {
            firm_id: firm_id,
            requirement_id: requirement_id,
            vault_document_id: vault_document_id,
            requested_by_id: requested_by_id,
            outcome: outcome.to_string(),
            detected_kind: "indeterminado".to_string(),
            kind_matches: None::<bool>,
            legibility: "indeterminado".to_string(),
            detected_issue_date: None::<civil::Date>,
            detected_expiry_date: None::<civil::Date>,
            age_days: None::<i32>,
            within_max_age: None::<bool>,
            holder_name_matches: "indeterminado".to_string(),
            completeness: "indeterminado".to_string(),
            confidence: "indeterminado".to_string(),
            issues_json_encrypted: issues_encrypted,
            summary_encrypted: Some(summary_encrypted),
            provider: None::<String>,
            model: None::<String>,
            finish_reason: None::<String>,
            input_tokens: None::<i64>,
            output_tokens: None::<i64>,
            thought_tokens: None::<i64>,
            total_tokens: None::<i64>,
            request_id: None::<String>,
        })
        .await?;

        Ok(())
    })
    .await
}

#[derive(db::FromRow)]
pub(super) struct LockedRequirementState {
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
        "IA no ERP desabilitada: validação manual necessária.",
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
    outcome: &str,
    next_status: &str,
    manual_validation: bool,
    message: &str,
) -> laravel::Result<()> {
    let issues_json = serde_json::to_string(&vec![message])?;
    let issues_encrypted = crypt::encrypt_string(&issues_json)?;
    let summary_encrypted = crypt::encrypt_string(message)?;
    let firm_id = requirement.firm_id;
    let requirement_id = requirement.id;

    db::transaction(async |tx| {
        if !lock_is_current(tx, firm_id, requirement_id, vault_document_id).await? {
            return Ok(());
        }

        update!(requirement {
            vault_document_id: Some(vault_document_id),
            status: next_status.to_string(),
            manual_validation: manual_validation,
        })
        .await?;

        create!(DocumentValidationResult {
            firm_id: firm_id,
            requirement_id: requirement_id,
            vault_document_id: vault_document_id,
            requested_by_id: requested_by_id,
            outcome: outcome.to_string(),
            detected_kind: "indeterminado".to_string(),
            kind_matches: None::<bool>,
            legibility: "indeterminado".to_string(),
            detected_issue_date: None::<civil::Date>,
            detected_expiry_date: None::<civil::Date>,
            age_days: None::<i32>,
            within_max_age: None::<bool>,
            holder_name_matches: "indeterminado".to_string(),
            completeness: "indeterminado".to_string(),
            confidence: "indeterminado".to_string(),
            issues_json_encrypted: issues_encrypted,
            summary_encrypted: Some(summary_encrypted),
            provider: None::<String>,
            model: None::<String>,
            finish_reason: None::<String>,
            input_tokens: None::<i64>,
            output_tokens: None::<i64>,
            thought_tokens: None::<i64>,
            total_tokens: None::<i64>,
            request_id: None::<String>,
        })
        .await?;

        Ok(())
    })
    .await
}
