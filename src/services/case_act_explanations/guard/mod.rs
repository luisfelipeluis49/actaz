//! Deterministic numeric-fact guard and safe static pt-BR fallback templates (#220, ADR 0082).

mod extract;
mod written;

use std::collections::{BTreeSet, HashSet};

use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::models::case_act_explanation::{
    ACT_AUDIENCIA, ACT_CITACAO, ACT_DECISAO, ACT_DESPACHO, ACT_MOVIMENTACAO, ACT_PUBLICACAO, ACT_SENTENCA,
    ACT_TRANSITO, SOURCE_PUBLICATION,
};

use extract::extract_tokens;

const MAX_REJECTED_TOKENS: usize = 32;
const MAX_TOKEN_CHARS: usize = 64;

pub const STATIC_DISCLAIMER_PT: &str = "Esta é uma explicação informativa preparada pelo escritório. \
Em caso de dúvida, fale com a equipe responsável pelo seu processo.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredActFacts {
    pub act_kind: String,
    pub act_date: Option<String>,
    pub case_number: Option<String>,
    pub court: Option<String>,
    pub summary_excerpt: String,
    #[serde(default)]
    pub extra_allowed_facts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuardVerdict {
    Passed,
    Rejected { rejected_tokens: Vec<String> },
}

#[derive(Clone, Debug)]
pub(super) struct ExtractedToken {
    pub canonical: String,
    pub display: String,
}

/// Verifies that every numeric, date, currency, percentage, CNJ, time, written-number,
/// Roman-numeral, and statutory token in `candidate` is grounded in `facts`.
/// Any single ungrounded token rejects the candidate.
pub fn verify_numeric_facts(candidate: &str, facts: &StructuredActFacts) -> GuardVerdict {
    let allowed = build_allowed_tokens(facts);
    let found = extract_tokens(candidate);
    let mut rejected = BTreeSet::new();
    for token in found {
        if allowed.contains(&token.canonical) {
            continue;
        }
        let trimmed: String = token.display.trim().chars().take(MAX_TOKEN_CHARS).collect();
        if !trimmed.is_empty() {
            rejected.insert(trimmed);
        }
    }
    if rejected.is_empty() {
        GuardVerdict::Passed
    } else {
        GuardVerdict::Rejected {
            rejected_tokens: rejected.into_iter().take(MAX_REJECTED_TOKENS).collect(),
        }
    }
}

fn build_allowed_tokens(facts: &StructuredActFacts) -> HashSet<String> {
    let mut allowed = HashSet::new();
    if let Some(date) = facts.act_date.as_deref()
        && let Some((y, m, d)) = parse_iso_ymd(date)
    {
        add_date_components(y, m, d, &mut allowed);
    }
    if let Some(cnj) = facts.case_number.as_deref() {
        add_text_tokens(cnj, &mut allowed);
    }
    if let Some(court) = facts.court.as_deref() {
        add_text_tokens(court, &mut allowed);
    }
    add_text_tokens(&facts.summary_excerpt, &mut allowed);
    for extra in &facts.extra_allowed_facts {
        add_text_tokens(extra, &mut allowed);
    }
    allowed
}

fn add_text_tokens(text: &str, allowed: &mut HashSet<String>) {
    for token in extract_tokens(text) {
        if let Some(iso) = token.canonical.strip_prefix("date:")
            && let Some((y, m, d)) = parse_iso_ymd(iso)
        {
            add_date_components(y, m, d, allowed);
        } else {
            allowed.insert(token.canonical);
        }
    }
}

/// Emits ONLY the canonical `date:YYYY-MM-DD` token; never leaks bare day/month/year numbers.
fn add_date_components(year: u32, month: u32, day: u32, allowed: &mut HashSet<String>) {
    if is_valid_ymd(year, month, day) {
        allowed.insert(format!("date:{year:04}-{month:02}-{day:02}"));
    }
}

pub(super) fn is_valid_ymd(year: u32, month: u32, day: u32) -> bool {
    if !(1000..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return false;
    }
    Date::new(year as i16, month as i8, day as i8).is_ok()
}

pub(super) fn parse_iso_ymd(iso: &str) -> Option<(u32, u32, u32)> {
    let mut parts = iso.trim().split('-');
    let y: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !is_valid_ymd(y, m, d) {
        return None;
    }
    Some((y, m, d))
}

pub fn format_iso_date_br(iso: &str) -> Option<String> {
    let (y, m, d) = parse_iso_ymd(iso)?;
    Some(format!("{d:02}/{m:02}/{y:04}"))
}

/// Deterministic safe pt-BR template containing ONLY facts present in `facts`.
pub fn static_fallback_explanation(facts: &StructuredActFacts) -> String {
    let lead = match facts.act_kind.as_str() {
        ACT_CITACAO => {
            "Houve registro de citação no seu processo. Esse ato comunica oficialmente a parte sobre a existência da ação."
        }
        ACT_AUDIENCIA => {
            "Houve registro relacionado a audiência no seu processo. A equipe está acompanhando as orientações e providências necessárias."
        }
        ACT_SENTENCA => {
            "Foi registrada uma sentença no seu processo. A equipe está analisando o conteúdo para orientar os próximos passos."
        }
        ACT_TRANSITO => {
            "Foi registrado o trânsito em julgado no seu processo, indicando o encerramento da fase recursal."
        }
        ACT_DESPACHO => {
            "O juízo proferiu um despacho de andamento no seu processo. A equipe já está verificando as providências cabíveis."
        }
        ACT_DECISAO => {
            "O juízo proferiu uma decisão no seu processo. A equipe está analisando os detalhes para definir os próximos passos."
        }
        ACT_PUBLICACAO => {
            "Foi disponibilizada uma nova publicação oficial referente ao seu processo. A equipe está acompanhando o conteúdo."
        }
        _ => "Houve uma nova movimentação registrada no seu processo. A equipe já está acompanhando o andamento.",
    };
    let mut parts = vec![lead.to_string()];
    if let Some(br_date) = facts.act_date.as_deref().and_then(format_iso_date_br) {
        parts.push(format!("Data do registro: {br_date}."));
    }
    if let Some(court) = facts.court.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("Órgão/Tribunal: {court}."));
    }
    if let Some(cnj) = facts.case_number.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("Processo: {cnj}."));
    }
    parts.push(STATIC_DISCLAIMER_PT.to_string());
    parts.join(" ")
}

/// Infers a canonical `act_kind` from raw publication/movement text when not explicitly provided.
pub fn infer_act_kind(source_kind: &str, text: &str) -> &'static str {
    let lower = text.to_lowercase();
    if lower.contains("trânsito em julgado") || lower.contains("transito em julgado") {
        return ACT_TRANSITO;
    }
    if lower.contains("sentença") || lower.contains("sentenca") {
        return ACT_SENTENCA;
    }
    if lower.contains("audiência") || lower.contains("audiencia") {
        return ACT_AUDIENCIA;
    }
    if lower.contains("citação") || lower.contains("citacao") {
        return ACT_CITACAO;
    }
    if lower.contains("decisão") || lower.contains("decisao") {
        return ACT_DECISAO;
    }
    if lower.contains("despacho") {
        return ACT_DESPACHO;
    }
    if source_kind == SOURCE_PUBLICATION {
        ACT_PUBLICACAO
    } else {
        ACT_MOVIMENTACAO
    }
}
