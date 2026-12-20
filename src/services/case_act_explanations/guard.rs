//! Deterministic numeric-fact guard and safe static pt-BR fallback templates (#220, ADR 0082).

use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::models::case_act_explanation::{
    ACT_AUDIENCIA, ACT_CITACAO, ACT_DECISAO, ACT_DESPACHO, ACT_MOVIMENTACAO, ACT_PUBLICACAO, ACT_SENTENCA, ACT_TRANSITO,
};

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
struct ExtractedToken {
    canonical: String,
    display: String,
}

fn cnj_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b\d{7}-\d{2}\.\d{4}\.\d\.\d{2}\.\d{4}\b").expect("cnj regex"))
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})\b").expect("iso date regex"))
}

fn br_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{1,2})/(\d{1,2})/(\d{2,4})\b").expect("br date regex"))
}

fn pt_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d{1,2})\s+de\s+(janeiro|fevereiro|mar[çc]o|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro)\s+de\s+(\d{4})\b",
        )
        .expect("pt date regex")
    })
}

fn currency_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"R\$\s*(\d+(?:[.,]\d+)*)").expect("currency regex"))
}

fn percent_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d+(?:[.,]\d+)?)%").expect("percent regex"))
}

fn article_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(?:art\.?|artigo)\s*(\d+)[º°o]?\b").expect("article regex"))
}

fn law_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(lei|decreto|lc|ec|mp)\s*(?:n[º°.]?\s*)?(\d[\d./-]*)\b").expect("law regex"))
}

fn paragraph_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"§\s*(\d+)[º°o]?").expect("paragraph regex"))
}

fn sumula_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\bs[úu]mula\s*(?:vinculante\s*)?(\d+)\b").expect("sumula regex"))
}

fn time_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{1,2})(?:h(\d{2})?|:(\d{2}))\b").expect("time regex"))
}

fn number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+(?:[.,]\d+)*").expect("number regex"))
}

/// Verifies that every numeric, date, currency, percentage, CNJ, time, and statutory token in `candidate`
/// is grounded in `facts`. Any single ungrounded token rejects the candidate.
pub fn verify_numeric_facts(candidate: &str, facts: &StructuredActFacts) -> GuardVerdict {
    let allowed = build_allowed_tokens(facts);
    let found = extract_tokens(candidate);
    let mut rejected = BTreeSet::new();
    for token in found {
        if !allowed.contains(&token.canonical) {
            let trimmed: String = token.display.trim().chars().take(MAX_TOKEN_CHARS).collect();
            if !trimmed.is_empty() {
                rejected.insert(trimmed);
            }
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
    if let Some(date) = facts.act_date.as_deref() {
        add_text_tokens(date, &mut allowed);
        if let Some((y, m, d)) = parse_iso_ymd(date) {
            add_date_components(y, m, d, &mut allowed);
        }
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
        }
        allowed.insert(token.canonical);
    }
}

fn add_date_components(year: u32, month: u32, day: u32, allowed: &mut HashSet<String>) {
    allowed.insert(format!("date:{year:04}-{month:02}-{day:02}"));
    allowed.insert(format!("num:{day}"));
    allowed.insert(format!("num:{month}"));
    allowed.insert(format!("num:{year}"));
}

fn extract_tokens(input: &str) -> Vec<ExtractedToken> {
    let mut work = input.to_string();
    let mut out = Vec::new();
    extract_cnj(&mut work, &mut out);
    extract_dates(&mut work, &mut out);
    extract_currency_and_percent(&mut work, &mut out);
    extract_statutory(&mut work, &mut out);
    extract_times(&mut work, &mut out);
    extract_numbers(&work, &mut out);
    out
}

fn mask_spans(work: &mut String, spans: &[(usize, usize)]) {
    if spans.is_empty() {
        return;
    }
    let mut bytes = std::mem::take(work).into_bytes();
    for &(start, end) in spans {
        for b in &mut bytes[start..end] {
            *b = b' ';
        }
    }
    *work = String::from_utf8(bytes).expect("regex spans align to utf-8 boundaries");
}

fn extract_cnj(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for m in cnj_re().find_iter(work) {
        let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
        out.push(ExtractedToken {
            canonical: format!("cnj:{digits}"),
            display: m.as_str().to_string(),
        });
        spans.push((m.start(), m.end()));
    }
    mask_spans(work, &spans);
}

fn extract_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    extract_iso_dates(work, out);
    extract_br_dates(work, out);
    extract_pt_dates(work, out);
}

fn extract_iso_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in iso_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let y: u32 = cap[1].parse().unwrap_or(0);
        let m: u32 = cap[2].parse().unwrap_or(0);
        let d: u32 = cap[3].parse().unwrap_or(0);
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_br_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in br_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let d: u32 = cap[1].parse().unwrap_or(0);
        let m: u32 = cap[2].parse().unwrap_or(0);
        let raw_y: u32 = cap[3].parse().unwrap_or(0);
        let y = if cap[3].len() == 2 { 2000 + raw_y } else { raw_y };
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_pt_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in pt_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let d: u32 = cap[1].parse().unwrap_or(0);
        let Some(m) = pt_month_number(&cap[2]) else { continue };
        let y: u32 = cap[3].parse().unwrap_or(0);
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_currency_and_percent(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in currency_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let norm = normalize_decimal(&cap[1]);
        out.push(ExtractedToken {
            canonical: format!("brl:{norm}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
    let mut pct_spans = Vec::new();
    for cap in percent_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let norm = normalize_decimal(&cap[1]);
        out.push(ExtractedToken {
            canonical: format!("pct:{norm}"),
            display: full.as_str().to_string(),
        });
        pct_spans.push((full.start(), full.end()));
    }
    mask_spans(work, &pct_spans);
}

fn extract_statutory(work: &mut String, out: &mut Vec<ExtractedToken>) {
    collect_single_capture(work, article_re(), "art", out);
    collect_law_captures(work, out);
    collect_single_capture(work, paragraph_re(), "par", out);
    collect_single_capture(work, sumula_re(), "sumula", out);
}

fn collect_single_capture(work: &mut String, re: &Regex, prefix: &str, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in re.captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let num = cap[1].trim_start_matches('0');
        let num = if num.is_empty() { "0" } else { num };
        out.push(ExtractedToken {
            canonical: format!("{prefix}:{num}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn collect_law_captures(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in law_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let kind = cap[1].to_lowercase();
        let num: String = cap[2].chars().filter(|c| *c != '.').collect();
        out.push(ExtractedToken {
            canonical: format!("law:{kind}:{num}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_times(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in time_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let hour: u32 = cap[1].parse().unwrap_or(0);
        let min_str = cap.get(2).or_else(|| cap.get(3)).map_or("00", |m| m.as_str());
        let min: u32 = min_str.parse().unwrap_or(0);
        out.push(ExtractedToken {
            canonical: format!("time:{hour:02}:{min:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_numbers(work: &str, out: &mut Vec<ExtractedToken>) {
    for m in number_re().find_iter(work) {
        let norm = normalize_decimal(m.as_str());
        out.push(ExtractedToken {
            canonical: format!("num:{norm}"),
            display: m.as_str().to_string(),
        });
    }
}

fn normalize_decimal(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['.', ',']);
    let (int_part, frac_part) = split_decimal(trimmed);
    let clean_int: String = int_part.chars().filter(char::is_ascii_digit).collect();
    let int_norm = clean_int.trim_start_matches('0');
    let int_norm = if int_norm.is_empty() { "0" } else { int_norm };
    match frac_part {
        Some(f) => {
            let trimmed_frac = f.trim_end_matches('0');
            if trimmed_frac.is_empty() {
                int_norm.to_string()
            } else {
                format!("{int_norm}.{trimmed_frac}")
            }
        }
        None => int_norm.to_string(),
    }
}

fn split_decimal(raw: &str) -> (&str, Option<&str>) {
    if let Some((l, r)) = raw.rsplit_once(',') {
        return (l, Some(r));
    }
    if let Some((l, r)) = raw.rsplit_once('.')
        && r.len() != 3
    {
        return (l, Some(r));
    }
    (raw, None)
}

fn parse_iso_ymd(iso: &str) -> Option<(u32, u32, u32)> {
    let mut parts = iso.trim().split('-');
    let y = parts.next()?.parse().ok()?;
    let m = parts.next()?.parse().ok()?;
    let d = parts.next()?.parse().ok()?;
    Some((y, m, d))
}

fn pt_month_number(name: &str) -> Option<u32> {
    match name.to_lowercase().as_str() {
        "janeiro" => Some(1),
        "fevereiro" => Some(2),
        "março" | "marco" => Some(3),
        "abril" => Some(4),
        "maio" => Some(5),
        "junho" => Some(6),
        "julho" => Some(7),
        "agosto" => Some(8),
        "setembro" => Some(9),
        "outubro" => Some(10),
        "novembro" => Some(11),
        "dezembro" => Some(12),
        _ => None,
    }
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
    if source_kind == crate::models::case_act_explanation::SOURCE_PUBLICATION {
        ACT_PUBLICACAO
    } else {
        ACT_MOVIMENTACAO
    }
}
