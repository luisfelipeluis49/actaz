//! Client document upload validation by agent (#60, ADR 0054).
//!
//! Reusable validation service for staff-side case checklists and future client portal (#62).
//! Never accepts or rejects a document automatically: produces an append-only finding that
//! a staff member confirms (`validado` or `recusado`).

use base64::Engine;
use laravel::crypt::{self, Encrypted};
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::civil;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::services::Gemini;
use crate::models::{
    Contact, DETECTED_KINDS, DocumentRequirement, DocumentRequirementPolicy, DocumentValidationResult, Firm, User,
    VaultDocument, expected_kind_label_pt,
};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agent_runtime::{CaseAccess, effective_erp_ai_enabled, resolve_case};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, LlmProvider, MessageRole,
};
use crate::services::vault;

const DEFAULT_MAX_INLINE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_MODEL_OUTPUT_BYTES: usize = 16 * 1024;
const MAX_ISSUES: usize = 20;
const MAX_ISSUE_CHARS: usize = 300;
const MAX_SUMMARY_CHARS: usize = 1000;

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidateDispatchOutcome {
    Queued,
    Manual,
    Sealed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelValidationOutput {
    pub detected_kind: String,
    pub legibility: String,
    pub detected_issue_date: Option<String>,
    pub detected_expiry_date: Option<String>,
    pub holder_name_matches: String,
    pub completeness: String,
    pub confidence: String,
    #[serde(default)]
    pub issues: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterministicEvaluation {
    pub outcome: &'static str,
    pub detected_kind: String,
    pub kind_matches: Option<bool>,
    pub legibility: String,
    pub detected_issue_date: Option<civil::Date>,
    pub detected_expiry_date: Option<civil::Date>,
    pub age_days: Option<i32>,
    pub within_max_age: Option<bool>,
    pub holder_name_matches: String,
    pub completeness: String,
    pub confidence: String,
    pub issues: Vec<String>,
    pub summary: String,
}

fn normalize_enum<'a>(value: &str, allowed: &[&'a str], fallback: &'a str) -> &'a str {
    let trimmed = value.trim().to_ascii_lowercase();
    allowed
        .iter()
        .copied()
        .find(|&item| item == trimmed)
        .unwrap_or(fallback)
}

fn parse_optional_date(raw: Option<&str>) -> Option<civil::Date> {
    let text = raw?.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("indeterminado") {
        return None;
    }
    text.parse::<civil::Date>().ok()
}

fn format_date_br(date: civil::Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

fn days_between(from: civil::Date, to: civil::Date) -> Option<i32> {
    let span = to.since(from).ok()?;
    Some(span.get_days())
}

/// Evaluates model output deterministically in Rust (AGENTS.md §5.5).
pub fn evaluate_findings(
    expected_kind: &str,
    max_age_days: Option<i32>,
    output: &ModelValidationOutput,
    today: civil::Date,
) -> DeterministicEvaluation {
    let detected_kind = normalize_enum(&output.detected_kind, &DETECTED_KINDS, "indeterminado").to_string();
    let legibility = normalize_enum(
        &output.legibility,
        &["ok", "poor", "unreadable", "indeterminado"],
        "indeterminado",
    )
    .to_string();
    let holder_name_matches = normalize_enum(
        &output.holder_name_matches,
        &["match", "mismatch", "indeterminado"],
        "indeterminado",
    )
    .to_string();
    let completeness = normalize_enum(
        &output.completeness,
        &["complete", "incomplete", "indeterminado"],
        "indeterminado",
    )
    .to_string();
    let confidence = normalize_enum(
        &output.confidence,
        &["high", "medium", "low", "indeterminado"],
        "indeterminado",
    )
    .to_string();

    let mut issues: Vec<String> = output
        .issues
        .iter()
        .map(|item| truncate_chars(item, MAX_ISSUE_CHARS))
        .filter(|item| !item.is_empty())
        .take(MAX_ISSUES)
        .collect();

    let kind_matches = if detected_kind == "indeterminado" {
        push_unique(
            &mut issues,
            "Tipo de documento não pôde ser identificado com segurança.".to_string(),
        );
        None
    } else {
        let matches = detected_kind == expected_kind;
        if !matches {
            push_unique(
                &mut issues,
                format!(
                    "Tipo de documento divergente: identificado como {} (esperado: {}).",
                    expected_kind_label_pt(&detected_kind),
                    expected_kind_label_pt(expected_kind),
                ),
            );
        }
        Some(matches)
    };

    let detected_issue_date = parse_optional_date(output.detected_issue_date.as_deref());
    let detected_expiry_date = parse_optional_date(output.detected_expiry_date.as_deref());

    let age_days = detected_issue_date.and_then(|issued| days_between(issued, today));
    let future_issue_date = age_days.is_some_and(|days| days < 0);
    if future_issue_date {
        push_unique(&mut issues, "Data de emissão posterior à data atual.".to_string());
    }

    let mut expired = false;
    if let Some(expiry) = detected_expiry_date
        && expiry < today
    {
        expired = true;
        push_unique(&mut issues, format!("Documento vencido em {}.", format_date_br(expiry)));
    }

    let within_max_age = if expired || future_issue_date {
        Some(false)
    } else if let Some(max_days) = max_age_days {
        match age_days {
            Some(days) => {
                let ok = days <= max_days;
                if !ok {
                    push_unique(
                        &mut issues,
                        format!("Documento emitido há {days} dias, acima do limite de {max_days} dias."),
                    );
                }
                Some(ok)
            }
            None => {
                push_unique(
                    &mut issues,
                    format!("Não foi possível verificar a data de emissão para o limite de {max_days} dias."),
                );
                None
            }
        }
    } else if detected_expiry_date.is_some() {
        Some(true)
    } else {
        None
    };

    match legibility.as_str() {
        "poor" => push_unique(
            &mut issues,
            "Legibilidade baixa; recomenda-se conferência manual.".to_string(),
        ),
        "unreadable" => push_unique(&mut issues, "Documento ilegível.".to_string()),
        "indeterminado" => push_unique(&mut issues, "Legibilidade não pôde ser determinada.".to_string()),
        _ => {}
    }

    match holder_name_matches.as_str() {
        "mismatch" => push_unique(&mut issues, "Nome do titular diverge do contato vinculado.".to_string()),
        "indeterminado" => push_unique(
            &mut issues,
            "Não foi possível confirmar se o titular corresponde ao contato.".to_string(),
        ),
        _ => {}
    }

    match completeness.as_str() {
        "incomplete" => push_unique(
            &mut issues,
            "Documento aparenta estar incompleto ou cortado.".to_string(),
        ),
        "indeterminado" => push_unique(&mut issues, "Completude do documento indeterminada.".to_string()),
        _ => {}
    }

    let needs_attention = kind_matches != Some(true)
        || within_max_age == Some(false)
        || (max_age_days.is_some() && within_max_age.is_none())
        || legibility != "ok"
        || holder_name_matches != "match"
        || completeness != "complete"
        || matches!(confidence.as_str(), "low" | "indeterminado")
        || !issues.is_empty();

    let outcome = if needs_attention { "requer_atencao" } else { "ok" };

    issues.truncate(MAX_ISSUES);

    let summary = if output.summary.trim().is_empty() {
        if outcome == "ok" {
            "Documento compatível com os critérios exigidos; aguarda confirmação da equipe.".to_string()
        } else {
            "Documento requer atenção da equipe antes da aprovação.".to_string()
        }
    } else {
        truncate_chars(&output.summary, MAX_SUMMARY_CHARS)
    };

    DeterministicEvaluation {
        outcome,
        detected_kind,
        kind_matches,
        legibility,
        detected_issue_date,
        detected_expiry_date,
        age_days,
        within_max_age,
        holder_name_matches,
        completeness,
        confidence,
        issues,
        summary,
    }
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if list.len() < MAX_ISSUES && !list.iter().any(|existing| existing == &item) {
        list.push(truncate_chars(&item, MAX_ISSUE_CHARS));
    }
}

fn content_part_for_document(mime_type: &str, bytes: &[u8]) -> Option<ContentPart> {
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

    let Some(legal_case) = crate::models::LegalCase::query()
        .filter(
            crate::models::LegalCase::firm_id.eq(requirement.firm_id)
                & crate::models::LegalCase::id.eq(requirement.legal_case_id),
        )
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if legal_case.is_sealed {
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

async fn record_non_ai_result(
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

async fn record_non_ai_result_opt(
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
struct LockedRequirementState {
    status: String,
    vault_document_id: Option<i64>,
}

async fn lock_is_current(
    tx: &mut db::AnyTransaction<'_>,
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

async fn record_non_ai_result_if_current(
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

/// Executes the LLM validation inside the background job.
#[inline(never)]
pub async fn execute_validation(
    provider: &dyn LlmProvider,
    user: Option<&User>,
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<()> {
    let requested_by_id = user.map(|u| u.id);
    if requirement.status != "em_validacao" || requirement.vault_document_id != Some(vault_document.id) {
        return Ok(());
    }

    if vault_document.firm_id != requirement.firm_id
        || vault_document.deleted_at.is_some()
        || vault_document.erased_at.is_some()
    {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Documento removido ou eliminado do Cofre.",
        )
        .await?;
        return Ok(());
    }

    match user {
        Some(u) => match resolve_case(u, requirement.firm_id, requirement.legal_case_id).await? {
            CaseAccess::NotFound => {
                record_non_ai_result_if_current(
                    requirement,
                    vault_document.id,
                    requested_by_id,
                    "error",
                    "requer_atencao",
                    false,
                    "Processo não encontrado ou sem permissão de visualização.",
                )
                .await?;
                return Ok(());
            }
            CaseAccess::Sealed { .. } => {
                record_non_ai_result_if_current(
                    requirement,
                    vault_document.id,
                    requested_by_id,
                    "sealed",
                    "requer_atencao",
                    true,
                    "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.",
                )
                .await?;
                return Ok(());
            }
            CaseAccess::Open(_) => {}
        },
        None => {
            let Some(lc) = crate::models::LegalCase::query()
                .filter(
                    crate::models::LegalCase::firm_id.eq(requirement.firm_id)
                        & crate::models::LegalCase::id.eq(requirement.legal_case_id),
                )
                .first()
                .await?
            else {
                record_non_ai_result_if_current(
                    requirement,
                    vault_document.id,
                    requested_by_id,
                    "error",
                    "requer_atencao",
                    false,
                    "Processo não encontrado ou sem permissão de visualização.",
                )
                .await?;
                return Ok(());
            };
            if lc.is_sealed {
                record_non_ai_result_if_current(
                    requirement,
                    vault_document.id,
                    requested_by_id,
                    "sealed",
                    "requer_atencao",
                    true,
                    "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.",
                )
                .await?;
                return Ok(());
            }
        }
    }

    if let Some(doc_case_id) = vault_document.legal_case_id
        && doc_case_id != requirement.legal_case_id
    {
        if let Some(u) = user {
            match resolve_case(u, vault_document.firm_id, doc_case_id).await? {
                CaseAccess::Open(_) => {}
                CaseAccess::Sealed { .. } => {
                    record_non_ai_result_if_current(
                        requirement,
                        vault_document.id,
                        requested_by_id,
                        "sealed",
                        "requer_atencao",
                        true,
                        "Documento vinculado a processo em segredo de justiça.",
                    )
                    .await?;
                    return Ok(());
                }
                CaseAccess::NotFound => {
                    record_non_ai_result_if_current(
                        requirement,
                        vault_document.id,
                        requested_by_id,
                        "error",
                        "requer_atencao",
                        false,
                        "Processo vinculado ao documento não encontrado ou sem permissão.",
                    )
                    .await?;
                    return Ok(());
                }
            }
        } else {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                "Documento vinculado a processo divergente.",
            )
            .await?;
            return Ok(());
        }
    }

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(requirement.firm_id) & Contact::id.eq(requirement.contact_id))
        .first()
        .await?;
    let Some(contact) = contact else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Contato vinculado não encontrado para conferência de titularidade.",
        )
        .await?;
        return Ok(());
    };

    let Ok(bytes) = vault::contents(vault_document).await else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Falha ao ler ou descriptografar o documento no Cofre.",
        )
        .await?;
        return Ok(());
    };
    let Some(media_part) = content_part_for_document(&vault_document.mime_type, &bytes) else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Formato de arquivo não suportado para validação automática por IA.",
        )
        .await?;
        return Ok(());
    };

    let expected_label = expected_kind_label_pt(&requirement.expected_kind);
    let age_hint = match requirement.max_age_days {
        Some(days) => format!(
            "Idade máxima prevista pelo escritório: {days} dias (apenas para referência; o sistema calculará a idade)."
        ),
        None => "Sem limite específico de idade.".to_string(),
    };
    let user_prompt = format!(
        "Analise o documento anexado para conferência cadastral.\n\
         Tipo esperado: {expected_label} ({}).\n\
         Nome do titular esperado (contato): {}\n\
         {age_hint}\n\
         Responda estritamente conforme o esquema JSON. Para qualquer campo que não possa ser determinado com clareza, use \"indeterminado\" (ou null para datas), nunca adivinhe.",
        requirement.expected_kind, contact.name
    );

    let firm = Firm::find(requirement.firm_id).await?;
    let firm_settings = firm.as_ref().map(FirmRoutingSettings::from_firm).unwrap_or_default();
    let usage = FirmMonthlyUsage::load(requirement.firm_id).await?;
    let decision = match agent_routing::select(
        &RoutingPurpose::ValidacaoDocumento,
        &RoutingFeatures {
            estimated_input_chars: bytes.len(),
            has_attachments: true,
            is_read_only: true,
            ..Default::default()
        },
        &firm_settings,
        &usage,
    ) {
        Ok(decision) => decision,
        Err(blocked) => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                blocked.pt_br_message(),
            )
            .await?;
            return Ok(());
        }
    };

    let request = CompletionRequest {
        tier: decision.tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(
                MessageRole::System,
                "Você é um assistente de triagem documental de um escritório de advocacia brasileiro. \
                 Analise o documento enviado em português (pt-BR). Extraia apenas o que estiver visível. \
                 Para qualquer informação ilegível ou ausente, informe \"indeterminado\" (ou null em datas) e nunca invente dados.",
            )),
            AgentTurn::Message(AgentMessage {
                role: MessageRole::User,
                content: user_prompt.clone(),
                parts: vec![ContentPart::Text { text: user_prompt }, media_part],
            }),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            temperature: Some(0.0),
            max_output_tokens: Some(1024),
            thinking_level: None,
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(validation_response_schema()),
        },
    };

    let completion = match provider.complete(&request).await {
        Ok(completion) => completion,
        Err(_) => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                "Falha ao consultar o provedor de IA para validação do documento.",
            )
            .await?;
            return Ok(());
        }
    };
    let call_tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    agent_routing::record_usage_event(
        requirement.firm_id,
        &RoutingPurpose::ValidacaoDocumento,
        decision.tier,
        Some(&completion.model),
        call_tokens,
    )
    .await?;

    if completion.content.len() > MAX_MODEL_OUTPUT_BYTES {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Resposta do provedor de IA excedeu o tamanho máximo permitido.",
        )
        .await?;
        return Ok(());
    }

    let Ok(parsed) = serde_json::from_str::<ModelValidationOutput>(completion.content.trim()) else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Resposta do provedor de IA em formato inesperado; realize conferência manual.",
        )
        .await?;
        return Ok(());
    };

    let eval = evaluate_findings(&requirement.expected_kind, requirement.max_age_days, &parsed, today);
    let next_status = if eval.outcome == "ok" {
        "recebido"
    } else {
        "requer_atencao"
    };

    let issues_json = serde_json::to_string(&eval.issues)?;
    let issues_encrypted = crypt::encrypt_string(&issues_json)?;
    let summary_encrypted = crypt::encrypt_string(&eval.summary)?;
    let firm_id = requirement.firm_id;
    let requirement_id = requirement.id;
    let vault_document_id = vault_document.id;

    let (input_tokens, output_tokens, thought_tokens, total_tokens) = match completion.usage {
        Some(u) => (
            u.input_tokens.map(|v| v as i64),
            u.output_tokens.map(|v| v as i64),
            u.thought_tokens.map(|v| v as i64),
            u.total_tokens.map(|v| v as i64),
        ),
        None => (None, None, None, None),
    };

    db::transaction(async |tx| {
        if lock_is_current(tx, firm_id, requirement_id, vault_document_id).await? {
            update!(requirement {
                vault_document_id: Some(vault_document_id),
                status: next_status.to_string(),
                manual_validation: false,
            })
            .await?;
        }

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
            provider: Some(completion.provider),
            model: Some(completion.model),
            finish_reason: completion.finish_reason,
            input_tokens: input_tokens,
            output_tokens: output_tokens,
            thought_tokens: thought_tokens,
            total_tokens: total_tokens,
            request_id: completion.request_id,
        })
        .await?;

        Ok(())
    })
    .await
}

fn validation_response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "detected_kind": {
                "type": "string",
                "enum": [
                    "rg_cnh",
                    "cpf",
                    "comprovante_residencia",
                    "procuracao",
                    "contrato_social",
                    "certidao",
                    "comprovante_renda",
                    "outro",
                    "indeterminado"
                ]
            },
            "legibility": {
                "type": "string",
                "enum": ["ok", "poor", "unreadable", "indeterminado"]
            },
            "detected_issue_date": {
                "type": ["string", "null"],
                "description": "YYYY-MM-DD ou null"
            },
            "detected_expiry_date": {
                "type": ["string", "null"],
                "description": "YYYY-MM-DD ou null"
            },
            "holder_name_matches": {
                "type": "string",
                "enum": ["match", "mismatch", "indeterminado"]
            },
            "completeness": {
                "type": "string",
                "enum": ["complete", "incomplete", "indeterminado"]
            },
            "confidence": {
                "type": "string",
                "enum": ["high", "medium", "low", "indeterminado"]
            },
            "issues": {
                "type": "array",
                "items": { "type": "string" }
            },
            "summary": {
                "type": "string"
            }
        },
        "required": [
            "detected_kind",
            "legibility",
            "detected_issue_date",
            "detected_expiry_date",
            "holder_name_matches",
            "completeness",
            "confidence",
            "issues",
            "summary"
        ]
    })
}

/// Rotates encrypted fields in `document_requirements` and `document_validation_results` (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = 0_u64;

    rotated += db::transaction(async |tx| {
        let mut count = 0_u64;
        let mut cursor = 0_i64;
        loop {
            let rows: Vec<ReqEncryptedRow> = tx
                .query(
                    "SELECT id, firm_id, label_encrypted, review_notes_encrypted
                     FROM document_requirements
                     WHERE id > $1
                     ORDER BY id ASC
                     LIMIT 100
                     FOR UPDATE",
                )
                .bind(cursor)
                .select_as()
                .await?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                cursor = row.id;
                let label_stale = row.label_encrypted.uses_previous_key();
                let notes_stale = row
                    .review_notes_encrypted
                    .as_ref()
                    .is_some_and(|n| n.uses_previous_key());
                if !label_stale && !notes_stale {
                    continue;
                }
                let new_label = if label_stale {
                    Some(crypt::encrypt_string(row.label_encrypted.as_str())?)
                } else {
                    None
                };
                let new_notes = match row.review_notes_encrypted {
                    Some(n) if n.uses_previous_key() => Some(crypt::encrypt_string(n.as_str())?),
                    _ => None,
                };
                tx.query(
                    "UPDATE document_requirements
                     SET label_encrypted = COALESCE($1, label_encrypted),
                         review_notes_encrypted = COALESCE($2, review_notes_encrypted)
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(new_label)
                .bind(new_notes)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await?;

    rotated += db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.document_validation_key_rotation = 'on'")
            .statement()
            .await?;
        let mut count = 0_u64;
        let mut cursor = 0_i64;
        loop {
            let rows: Vec<ResEncryptedRow> = tx
                .query(
                    "SELECT id, firm_id, issues_json_encrypted, summary_encrypted
                     FROM document_validation_results
                     WHERE id > $1
                     ORDER BY id ASC
                     LIMIT 100
                     FOR UPDATE",
                )
                .bind(cursor)
                .select_as()
                .await?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                cursor = row.id;
                let issues_stale = row.issues_json_encrypted.uses_previous_key();
                let summary_stale = row.summary_encrypted.as_ref().is_some_and(|s| s.uses_previous_key());
                if !issues_stale && !summary_stale {
                    continue;
                }
                let new_issues = if issues_stale {
                    Some(crypt::encrypt_string(row.issues_json_encrypted.as_str())?)
                } else {
                    None
                };
                let new_summary = match row.summary_encrypted {
                    Some(s) if s.uses_previous_key() => Some(crypt::encrypt_string(s.as_str())?),
                    _ => None,
                };
                tx.query(
                    "UPDATE document_validation_results
                     SET issues_json_encrypted = COALESCE($1, issues_json_encrypted),
                         summary_encrypted = COALESCE($2, summary_encrypted)
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(new_issues)
                .bind(new_summary)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await?;

    Ok(rotated)
}

#[derive(db::FromRow)]
struct ReqEncryptedRow {
    id: i64,
    firm_id: i64,
    label_encrypted: Encrypted<String>,
    review_notes_encrypted: Option<Encrypted<String>>,
}

#[derive(db::FromRow)]
struct ResEncryptedRow {
    id: i64,
    firm_id: i64,
    issues_json_encrypted: Encrypted<String>,
    summary_encrypted: Option<Encrypted<String>>,
}

/// Scrubs encrypted requirements and validation results for a case (on case sealing or case erasure).
/// Restores `actaz.erasure` after running so nested savepoint transactions (e.g. `#[laravel::test]`) never leak the GUC.
pub async fn scrub_for_case(firm_id: i64, legal_case_id: i64, placeholder: &str) -> laravel::Result<u64> {
    let scrubbed_text = crypt::encrypt_string(placeholder)?;
    let scrubbed_issues = crypt::encrypt_string(&serde_json::to_string(&vec![placeholder])?)?;

    let previous = db::query!("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    db::query!("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;

    let result = async {
        let reqs = db::query!(
            "UPDATE document_requirements
             SET label_encrypted = {scrubbed_text},
                 review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
                 updated_at = now()
             WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}"
        )
        .update()
        .await?;

        let results = db::query!(
            "UPDATE document_validation_results r
             SET issues_json_encrypted = {scrubbed_issues},
                 summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
                 detected_issue_date = NULL,
                 detected_expiry_date = NULL
             FROM document_requirements req
             WHERE r.firm_id = req.firm_id
               AND r.requirement_id = req.id
               AND req.firm_id = {firm_id}
               AND req.legal_case_id = {legal_case_id}"
        )
        .update()
        .await?;

        Ok(reqs + results)
    }
    .await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = db::query!("SELECT set_config('actaz.erasure', {restore}, true)")
        .select_one()
        .await;

    result
}

/// Scrubs or deletes document requirements and validation results for a contact (`crm_retention::process`).
/// Caller must run inside a transaction with `actaz.crm_erasure = 'on'`.
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    delete_rows: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    if delete_rows {
        db::query!(
            "DELETE FROM document_validation_results r
             USING document_requirements req
             WHERE r.firm_id = req.firm_id
               AND r.requirement_id = req.id
               AND req.firm_id = {firm_id}
               AND req.contact_id = {contact_id}"
        )
        .delete()
        .await?;
        db::query!(
            "DELETE FROM document_requirements
             WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
        )
        .delete()
        .await?;
    } else {
        let scrubbed_text = crypt::encrypt_string(placeholder)?;
        let scrubbed_issues = crypt::encrypt_string(&serde_json::to_string(&vec![placeholder])?)?;

        db::query!(
            "UPDATE document_requirements
             SET label_encrypted = {scrubbed_text},
                 review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
                 updated_at = now()
             WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
        )
        .update()
        .await?;

        db::query!(
            "UPDATE document_validation_results r
             SET issues_json_encrypted = {scrubbed_issues},
                 summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
                 detected_issue_date = NULL,
                 detected_expiry_date = NULL
             FROM document_requirements req
             WHERE r.firm_id = req.firm_id
               AND r.requirement_id = req.id
               AND req.firm_id = {firm_id}
               AND req.contact_id = {contact_id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

/// Scrubs personal review notes authored by a removed firm member.
/// Validation findings (`document_validation_results`) belong to the client's case documents
/// rather than the member who triggered validation, so they are preserved on member removal.
/// Caller must run inside `with_erasure` (`actaz.erasure = 'on'`).
pub async fn scrub_for_member(firm_id: i64, user_id: i64, placeholder: &str) -> laravel::Result<()> {
    let scrubbed_text = crypt::encrypt_string(placeholder)?;

    db::query!(
        "UPDATE document_requirements
         SET review_notes_encrypted = {scrubbed_text},
             updated_at = now()
         WHERE firm_id = {firm_id}
           AND reviewed_by_id = {user_id}
           AND review_notes_encrypted IS NOT NULL"
    )
    .update()
    .await?;

    Ok(())
}
