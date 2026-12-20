//! Strict official-host provenance validation and canonicalization (#216, ADR 0081).

use std::collections::HashSet;

use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{NORM_TYPES, NORM_VALIDITY_STATUSES};

use super::quality::{validate_article_text_quality, validate_text_quality};
use super::{ArticleImportRecord, ArticleInciso, ArticleParagraph, LegislationError, NormImportRecord};

pub const OFFICIAL_LEGISLATION_HOSTS: [&str; 4] = [
    "www.planalto.gov.br",
    "legislacao.planalto.gov.br",
    "www.lexml.gov.br",
    "normas.leg.br",
];

#[derive(Clone, Debug)]
pub struct ValidatedArticle {
    pub article_key: String,
    pub article_label: String,
    pub caput: String,
    pub paragraphs: Vec<ArticleParagraph>,
    pub incisos: Vec<ArticleInciso>,
    pub full_text: String,
    pub revoked: bool,
    pub revoked_by: Option<String>,
    pub redacao_dada_por: Option<String>,
    pub source_url: String,
    pub content_sha256: String,
    pub fetched_at: Timestamp,
}

#[derive(Clone, Debug)]
pub struct ValidatedNorm {
    pub urn: String,
    pub norm_type: String,
    pub code: String,
    pub number: String,
    pub year: i32,
    pub title: String,
    pub ementa: String,
    pub source_url: String,
    pub content_sha256: String,
    pub validity_status: String,
    pub validity_checked_at: Option<Timestamp>,
    pub fetched_at: Timestamp,
    pub articles: Vec<ValidatedArticle>,
}

/// Normalizes CRLF/CR to LF and trims outer whitespace.
pub fn normalize_text(raw: &str) -> String {
    raw.replace("\r\n", "\n").replace('\r', "\n").trim().to_string()
}

/// Computes lowercase hex SHA-256 of normalized text.
pub fn compute_sha256(text: &str) -> String {
    let canonical = normalize_text(text);
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

/// Normalizes an article reference (`"Art. 219"`, `"5º"`, `"Art. 1.179"`, `"219-A"`) to a
/// canonical lowercase lookup key (`"219"`, `"5"`, `"1179"`, `"219-a"`).
pub fn normalize_article_key(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("artigo")
        .or_else(|| lower.strip_prefix("art."))
        .or_else(|| lower.strip_prefix("art"))
        .unwrap_or(&lower)
        .trim();
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
        }
    }
    out.trim_matches('-').to_string()
}

/// Validates that `raw` is a clean HTTPS URL pointing strictly to an official Brazilian federal host.
pub fn validate_official_legislation_url(raw: &str) -> Result<String, LegislationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(LegislationError::UntrustedSourceUrl(trimmed.to_string()));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(LegislationError::UntrustedSourceUrl(trimmed.to_string()));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        return Err(LegislationError::UntrustedSourceUrl(trimmed.to_string()));
    }
    let host = extract_official_host(authority, trimmed)?;
    if !OFFICIAL_LEGISLATION_HOSTS.contains(&host.as_str()) {
        return Err(LegislationError::UntrustedSourceUrl(trimmed.to_string()));
    }
    Ok(trimmed.to_string())
}

fn extract_official_host(authority: &str, full_url: &str) -> Result<String, LegislationError> {
    match authority.split_once(':') {
        None => Ok(authority.to_ascii_lowercase()),
        Some((host, "443")) if !host.is_empty() => Ok(host.to_ascii_lowercase()),
        Some(_) => Err(LegislationError::UntrustedSourceUrl(full_url.to_string())),
    }
}

fn require_non_empty(value: &str, field: &'static str, max_chars: usize) -> Result<String, LegislationError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(LegislationError::InvalidField(field, "não pode ser vazio"));
    }
    if trimmed.chars().count() > max_chars {
        return Err(LegislationError::InvalidField(
            field,
            "excede o tamanho máximo permitido",
        ));
    }
    Ok(trimmed.to_string())
}

fn optional_trimmed(
    value: Option<&str>,
    field: &'static str,
    max_chars: usize,
) -> Result<Option<String>, LegislationError> {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > max_chars {
        return Err(LegislationError::InvalidField(
            field,
            "excede o tamanho máximo permitido",
        ));
    }
    validate_text_quality(field, trimmed).map_err(LegislationError::TextQuality)?;
    Ok(Some(trimmed.to_string()))
}

fn verify_or_compute_sha256(canonical_text: &str, provided: Option<&str>) -> Result<String, LegislationError> {
    let computed = compute_sha256(canonical_text);
    if let Some(expected) = provided.map(str::trim).filter(|s| !s.is_empty())
        && !expected.eq_ignore_ascii_case(&computed)
    {
        return Err(LegislationError::HashMismatch {
            expected: expected.to_string(),
            computed,
        });
    }
    Ok(computed)
}

/// Validates norm provenance, text quality, and all nested articles before persistence.
pub fn validate_norm_import(rec: &NormImportRecord) -> Result<ValidatedNorm, LegislationError> {
    let norm_type = rec.norm_type.trim().to_ascii_lowercase();
    if !NORM_TYPES.contains(&norm_type.as_str()) {
        return Err(LegislationError::InvalidField("norm_type", "tipo de norma inválido"));
    }
    let validity_status = rec.validity_status.trim().to_ascii_lowercase();
    if !NORM_VALIDITY_STATUSES.contains(&validity_status.as_str()) {
        return Err(LegislationError::InvalidField(
            "validity_status",
            "status de vigência inválido",
        ));
    }
    if validity_status == "vigente" && rec.validity_checked_at.is_none() {
        return Err(LegislationError::UnverifiedVigente);
    }
    if !(1824..=2100).contains(&rec.year) {
        return Err(LegislationError::InvalidField(
            "year",
            "ano fora do intervalo 1824..=2100",
        ));
    }
    build_validated_norm(rec, norm_type, validity_status)
}

fn build_validated_norm(
    rec: &NormImportRecord,
    norm_type: String,
    validity_status: String,
) -> Result<ValidatedNorm, LegislationError> {
    let urn = require_non_empty(&rec.urn, "urn", 200)?;
    let code = require_non_empty(&rec.code, "code", 64)?;
    let number = require_non_empty(&rec.number, "number", 48)?;
    let title = require_non_empty(&rec.title, "title", 320)?;
    let ementa = normalize_text(&rec.ementa);
    if ementa.is_empty() {
        return Err(LegislationError::InvalidField("ementa", "não pode ser vazio"));
    }
    validate_text_quality("title", &title).map_err(LegislationError::TextQuality)?;
    validate_text_quality("ementa", &ementa).map_err(LegislationError::TextQuality)?;
    let source_url = validate_official_legislation_url(&rec.source_url)?;
    let articles = validate_articles(&rec.articles)?;
    let norm_digest_input = build_norm_digest_input(&title, &ementa, &articles);
    let content_sha256 = verify_or_compute_sha256(&norm_digest_input, rec.content_sha256.as_deref())?;

    Ok(ValidatedNorm {
        urn,
        norm_type,
        code,
        number,
        year: rec.year,
        title,
        ementa,
        source_url,
        content_sha256,
        validity_status,
        validity_checked_at: rec.validity_checked_at,
        fetched_at: rec.fetched_at,
        articles,
    })
}

fn build_norm_digest_input(title: &str, ementa: &str, articles: &[ValidatedArticle]) -> String {
    let mut parts = vec![title.to_string(), ementa.to_string()];
    for art in articles {
        parts.push(format!("{}:{}", art.article_key, art.content_sha256));
    }
    parts.join("\n")
}

fn validate_articles(records: &[ArticleImportRecord]) -> Result<Vec<ValidatedArticle>, LegislationError> {
    let mut out = Vec::with_capacity(records.len());
    let mut seen_keys = HashSet::with_capacity(records.len());
    for rec in records {
        let validated = validate_single_article(rec)?;
        if !seen_keys.insert(validated.article_key.clone()) {
            return Err(LegislationError::InvalidField(
                "article_key",
                "chave de artigo duplicada na mesma norma",
            ));
        }
        out.push(validated);
    }
    Ok(out)
}

fn build_article_digest_input(
    full_text: &str,
    paragraphs: &[ArticleParagraph],
    incisos: &[ArticleInciso],
    revoked: bool,
    revoked_by: Option<&str>,
    redacao_dada_por: Option<&str>,
) -> Result<String, LegislationError> {
    let p_json = serde_json::to_string(paragraphs)
        .map_err(|_| LegislationError::InvalidField("paragraphs", "erro ao serializar parágrafos"))?;
    let i_json = serde_json::to_string(incisos)
        .map_err(|_| LegislationError::InvalidField("incisos", "erro ao serializar incisos"))?;
    Ok(format!(
        "{full_text}\nparagraphs:{p_json}\nincisos:{i_json}\nrevoked:{revoked}\nrevoked_by:{}\nredacao_dada_por:{}",
        revoked_by.unwrap_or(""),
        redacao_dada_por.unwrap_or("")
    ))
}

fn validate_single_article(rec: &ArticleImportRecord) -> Result<ValidatedArticle, LegislationError> {
    let article_key = normalize_article_key(&rec.article_key);
    if article_key.is_empty() || article_key.chars().count() > 48 {
        return Err(LegislationError::InvalidField(
            "article_key",
            "chave de artigo inválida",
        ));
    }
    let article_label = require_non_empty(&rec.article_label, "article_label", 80)?;
    let caput = normalize_text(&rec.caput);
    let full_text = normalize_text(&rec.full_text);
    validate_article_text_quality(&caput, &full_text).map_err(LegislationError::TextQuality)?;
    validate_nested_items(&rec.paragraphs, &rec.incisos)?;
    let source_url = validate_official_legislation_url(&rec.source_url)?;
    let revoked_by = optional_trimmed(rec.revoked_by.as_deref(), "revoked_by", 200)?;
    let redacao_dada_por = optional_trimmed(rec.redacao_dada_por.as_deref(), "redacao_dada_por", 200)?;
    let digest = build_article_digest_input(
        &full_text,
        &rec.paragraphs,
        &rec.incisos,
        rec.revoked,
        revoked_by.as_deref(),
        redacao_dada_por.as_deref(),
    )?;
    let content_sha256 = verify_or_compute_sha256(&digest, rec.content_sha256.as_deref())?;
    Ok(assemble_validated_article(
        rec,
        article_key,
        article_label,
        caput,
        full_text,
        revoked_by,
        redacao_dada_por,
        source_url,
        content_sha256,
    ))
}

#[allow(clippy::too_many_arguments)]
fn assemble_validated_article(
    rec: &ArticleImportRecord,
    article_key: String,
    article_label: String,
    caput: String,
    full_text: String,
    revoked_by: Option<String>,
    redacao_dada_por: Option<String>,
    source_url: String,
    content_sha256: String,
) -> ValidatedArticle {
    ValidatedArticle {
        article_key,
        article_label,
        caput,
        paragraphs: rec.paragraphs.clone(),
        incisos: rec.incisos.clone(),
        full_text,
        revoked: rec.revoked,
        revoked_by,
        redacao_dada_por,
        source_url,
        content_sha256,
        fetched_at: rec.fetched_at,
    }
}

fn validate_nested_items(paragraphs: &[ArticleParagraph], incisos: &[ArticleInciso]) -> Result<(), LegislationError> {
    for p in paragraphs {
        validate_text_quality("paragraph", &p.text).map_err(LegislationError::TextQuality)?;
        validate_incisos(&p.incisos)?;
    }
    validate_incisos(incisos)?;
    Ok(())
}

fn validate_incisos(incisos: &[ArticleInciso]) -> Result<(), LegislationError> {
    for inc in incisos {
        validate_text_quality("inciso", &inc.text).map_err(LegislationError::TextQuality)?;
        for al in &inc.alineas {
            validate_text_quality("alinea", &al.text).map_err(LegislationError::TextQuality)?;
        }
    }
    Ok(())
}
