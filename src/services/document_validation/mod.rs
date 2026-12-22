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
    AgentCompletion, AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, JOB_CALL_BUDGET,
    LlmProvider, MessageRole, ModelTier,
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

const LEGIBILITY: [&str; 4] = ["ok", "poor", "unreadable", "indeterminado"];
const HOLDER_MATCH: [&str; 3] = ["match", "mismatch", "indeterminado"];
const COMPLETENESS: [&str; 3] = ["complete", "incomplete", "indeterminado"];
const CONFIDENCE: [&str; 4] = ["high", "medium", "low", "indeterminado"];

/// Model enum fields normalised to their allowed values.
struct Normalized {
    detected_kind: String,
    legibility: String,
    holder_name_matches: String,
    completeness: String,
    confidence: String,
}

impl Normalized {
    fn from_output(output: &ModelValidationOutput) -> Self {
        let field = |value: &str, allowed: &[&str]| normalize_enum(value, allowed, "indeterminado").to_string();
        Self {
            detected_kind: field(&output.detected_kind, &DETECTED_KINDS),
            legibility: field(&output.legibility, &LEGIBILITY),
            holder_name_matches: field(&output.holder_name_matches, &HOLDER_MATCH),
            completeness: field(&output.completeness, &COMPLETENESS),
            confidence: field(&output.confidence, &CONFIDENCE),
        }
    }

    fn needs_attention(
        &self,
        kind_matches: Option<bool>,
        within_max_age: Option<bool>,
        max_age_days: Option<i32>,
    ) -> bool {
        kind_matches != Some(true)
            || within_max_age == Some(false)
            || (max_age_days.is_some() && within_max_age.is_none())
            || self.legibility != "ok"
            || self.holder_name_matches != "match"
            || self.completeness != "complete"
            || matches!(self.confidence.as_str(), "low" | "indeterminado")
    }
}

/// The model's own issues: truncated, non-empty, at most [`MAX_ISSUES`].
fn model_issues(output: &ModelValidationOutput) -> Vec<String> {
    output
        .issues
        .iter()
        .map(|item| truncate_chars(item, MAX_ISSUE_CHARS))
        .filter(|item| !item.is_empty())
        .take(MAX_ISSUES)
        .collect()
}

/// Evaluates model output deterministically in Rust (AGENTS.md §5.5).
pub fn evaluate_findings(
    expected_kind: &str,
    max_age_days: Option<i32>,
    output: &ModelValidationOutput,
    today: civil::Date,
) -> DeterministicEvaluation {
    let n = Normalized::from_output(output);
    let mut issues = model_issues(output);
    let kind_matches = check_kind(&mut issues, &n.detected_kind, expected_kind);
    let detected_issue_date = parse_optional_date(output.detected_issue_date.as_deref());
    let detected_expiry_date = parse_optional_date(output.detected_expiry_date.as_deref());
    let age_days = detected_issue_date.and_then(|issued| days_between(issued, today));
    let within_max_age = check_age(&mut issues, age_days, detected_expiry_date, max_age_days, today);
    push_quality_issues(&mut issues, &n);

    let needs_attention = n.needs_attention(kind_matches, within_max_age, max_age_days) || !issues.is_empty();
    let outcome = if needs_attention { "requer_atencao" } else { "ok" };
    issues.truncate(MAX_ISSUES);
    let summary = summarize(&output.summary, outcome);

    DeterministicEvaluation {
        outcome,
        detected_kind: n.detected_kind,
        kind_matches,
        legibility: n.legibility,
        detected_issue_date,
        detected_expiry_date,
        age_days,
        within_max_age,
        holder_name_matches: n.holder_name_matches,
        completeness: n.completeness,
        confidence: n.confidence,
        issues,
        summary,
    }
}

fn check_kind(issues: &mut Vec<String>, detected_kind: &str, expected_kind: &str) -> Option<bool> {
    if detected_kind == "indeterminado" {
        push_unique(
            issues,
            "Tipo de documento não pôde ser identificado com segurança.".to_string(),
        );
        return None;
    }
    let matches = detected_kind == expected_kind;
    if !matches {
        push_unique(
            issues,
            format!(
                "Tipo de documento divergente: identificado como {} (esperado: {}).",
                expected_kind_label_pt(detected_kind),
                expected_kind_label_pt(expected_kind),
            ),
        );
    }
    Some(matches)
}

/// Flags future issue dates, expiry and age limits; returns whether the document is within its max age.
fn check_age(
    issues: &mut Vec<String>,
    age_days: Option<i32>,
    expiry: Option<civil::Date>,
    max_age_days: Option<i32>,
    today: civil::Date,
) -> Option<bool> {
    let future_issue_date = age_days.is_some_and(|days| days < 0);
    if future_issue_date {
        push_unique(issues, "Data de emissão posterior à data atual.".to_string());
    }
    let expired = expiry.filter(|&expiry| expiry < today);
    if let Some(expiry) = expired {
        push_unique(issues, format!("Documento vencido em {}.", format_date_br(expiry)));
    }
    if expired.is_some() || future_issue_date {
        return Some(false);
    }
    let Some(max_days) = max_age_days else {
        return expiry.map(|_| true);
    };
    let Some(days) = age_days else {
        push_unique(
            issues,
            format!("Não foi possível verificar a data de emissão para o limite de {max_days} dias."),
        );
        return None;
    };
    let within = days <= max_days;
    if !within {
        push_unique(
            issues,
            format!("Documento emitido há {days} dias, acima do limite de {max_days} dias."),
        );
    }
    Some(within)
}

fn push_quality_issues(issues: &mut Vec<String>, n: &Normalized) {
    match n.legibility.as_str() {
        "poor" => push_unique(
            issues,
            "Legibilidade baixa; recomenda-se conferência manual.".to_string(),
        ),
        "unreadable" => push_unique(issues, "Documento ilegível.".to_string()),
        "indeterminado" => push_unique(issues, "Legibilidade não pôde ser determinada.".to_string()),
        _ => {}
    }
    match n.holder_name_matches.as_str() {
        "mismatch" => push_unique(issues, "Nome do titular diverge do contato vinculado.".to_string()),
        "indeterminado" => push_unique(
            issues,
            "Não foi possível confirmar se o titular corresponde ao contato.".to_string(),
        ),
        _ => {}
    }
    match n.completeness.as_str() {
        "incomplete" => push_unique(issues, "Documento aparenta estar incompleto ou cortado.".to_string()),
        "indeterminado" => push_unique(issues, "Completude do documento indeterminada.".to_string()),
        _ => {}
    }
}

fn summarize(model_summary: &str, outcome: &str) -> String {
    if !model_summary.trim().is_empty() {
        return truncate_chars(model_summary, MAX_SUMMARY_CHARS);
    }
    if outcome == "ok" {
        "Documento compatível com os critérios exigidos; aguarda confirmação da equipe.".to_string()
    } else {
        "Documento requer atenção da equipe antes da aprovação.".to_string()
    }
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if list.len() < MAX_ISSUES && !list.iter().any(|existing| existing == &item) {
        list.push(truncate_chars(&item, MAX_ISSUE_CHARS));
    }
}
