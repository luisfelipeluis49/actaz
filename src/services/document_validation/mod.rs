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
use crate::services::agent_runtime::{CaseAccess, effective_erp_ai_enabled, resolve_case, resolve_case_for_portal};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, LlmProvider, MessageRole,
};
use crate::services::vault;

mod dispatch;
mod execute;
mod privacy;

pub use dispatch::*;
pub use execute::*;
pub use privacy::*;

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
