//! Exact article, paragraph, inciso, and alínea extraction with citation & warning assembly.

use laravel::db::{self, FromRow};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::models::norm_validity_warning_pt;

use super::super::provenance::normalize_article_key;
use super::super::{ArticleAlinea, ArticleInciso, ArticleParagraph, LegislationError};
use super::{NormRow, contains_client_pii, format_timestamp_br, resolve_norm};

#[derive(Clone, Debug)]
pub struct ReadArticleRequest {
    pub norm: String,
    pub article: String,
    pub paragraph: Option<String>,
    pub inciso: Option<String>,
    pub alinea: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReadArticleHit {
    pub norm_id: i64,
    pub article_id: i64,
    pub norm_urn: String,
    pub norm_code: String,
    pub norm_number: String,
    pub norm_year: i32,
    pub norm_title: String,
    pub article_key: String,
    pub article_label: String,
    pub matched_excerpt: String,
    pub caput: String,
    pub full_text: String,
    pub citation: String,
    pub source_url: String,
    pub fetched_at: String,
    pub fetched_on_br: String,
    pub validity_status: String,
    pub validity_checked_at: Option<String>,
    pub revoked: bool,
    pub revoked_by: Option<String>,
    pub redacao_dada_por: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ReadArticleOutcome {
    Found(Box<ReadArticleHit>),
    NotFound { reason_pt_br: String },
}

#[derive(Debug, FromRow)]
struct ArticleRow {
    id: i64,
    article_key: String,
    article_label: String,
    caput: String,
    paragraphs_json: Value,
    incisos_json: Value,
    full_text: String,
    revoked: bool,
    revoked_by: Option<String>,
    redacao_dada_por: Option<String>,
    source_url: String,
    fetched_at: Timestamp,
}

struct SubItemMatch {
    excerpt: String,
    suffix: String,
    revoked: bool,
    redacao_dada_por: Option<String>,
}

/// Resolves a federal norm and exact article (plus optional paragraph, inciso, and alínea).
/// Never guesses on missing norms or sub-items.
pub async fn read_article(req: &ReadArticleRequest) -> Result<ReadArticleOutcome, LegislationError> {
    if contains_client_pii(&req.norm) || contains_client_pii(&req.article) {
        return Err(LegislationError::PiiInQuery);
    }
    let Some(norm) = resolve_norm(&req.norm).await? else {
        return Ok(ReadArticleOutcome::NotFound {
            reason_pt_br: format!(
                "Norma '{}' não encontrada no acervo federal oficial. Não presuma o texto do dispositivo.",
                req.norm.trim()
            ),
        });
    };
    let art_key = normalize_article_key(&req.article);
    let Some(article) = fetch_article(norm.id, &art_key).await? else {
        return Ok(ReadArticleOutcome::NotFound {
            reason_pt_br: format!(
                "Artigo '{}' não encontrado em {} no acervo federal oficial. Não presuma o texto do artigo.",
                req.article.trim(),
                norm.code
            ),
        });
    };
    Ok(resolve_sub_item(&norm, &article, req))
}

async fn fetch_article(norm_id: i64, article_key: &str) -> Result<Option<ArticleRow>, LegislationError> {
    if article_key.is_empty() {
        return Ok(None);
    }
    db::query!(
        "SELECT id, article_key, article_label, caput, paragraphs_json, incisos_json,
                full_text, revoked, revoked_by, redacao_dada_por, source_url, fetched_at
         FROM federal_norm_articles
         WHERE federal_norm_id = {norm_id} AND article_key = {article_key}
         LIMIT 1"
    )
    .select_one_as::<ArticleRow>()
    .await
    .map_err(LegislationError::from)
}

fn resolve_sub_item(norm: &NormRow, article: &ArticleRow, req: &ReadArticleRequest) -> ReadArticleOutcome {
    let paragraphs: Vec<ArticleParagraph> = serde_json::from_value(article.paragraphs_json.clone()).unwrap_or_default();
    let incisos: Vec<ArticleInciso> = serde_json::from_value(article.incisos_json.clone()).unwrap_or_default();

    let matched = match extract_sub_item(&paragraphs, &incisos, req) {
        Ok(m) => m,
        Err(reason_pt_br) => return ReadArticleOutcome::NotFound { reason_pt_br },
    };

    ReadArticleOutcome::Found(Box::new(build_read_hit(norm, article, matched)))
}

fn extract_sub_item(
    paragraphs: &[ArticleParagraph],
    caput_incisos: &[ArticleInciso],
    req: &ReadArticleRequest,
) -> Result<Option<SubItemMatch>, String> {
    if let Some(ref p_raw) = req.paragraph {
        let p_key = normalize_paragraph_key(p_raw);
        let p = paragraphs
            .iter()
            .find(|item| normalize_paragraph_key(&item.number) == p_key)
            .ok_or_else(|| format!("Parágrafo '{}' não encontrado neste artigo.", p_raw.trim()))?;
        return extract_from_paragraph(p, req.inciso.as_deref(), req.alinea.as_deref()).map(Some);
    }
    if let Some(ref inc_raw) = req.inciso {
        return extract_from_incisos(caput_incisos, inc_raw, req.alinea.as_deref(), "").map(Some);
    }
    if req.alinea.is_some() {
        return Err("Informe o inciso para consultar uma alínea específica.".to_string());
    }
    Ok(None)
}

fn extract_from_paragraph(
    p: &ArticleParagraph,
    inciso: Option<&str>,
    alinea: Option<&str>,
) -> Result<SubItemMatch, String> {
    let p_label = format_paragraph_label(&p.number);
    if let Some(inc_raw) = inciso {
        return extract_from_incisos(&p.incisos, inc_raw, alinea, &format!(", {p_label}"));
    }
    if alinea.is_some() {
        return Err("Informe o inciso para consultar uma alínea específica.".to_string());
    }
    Ok(SubItemMatch {
        excerpt: format!("{p_label} {}", p.text),
        suffix: format!(", {p_label}"),
        revoked: p.revoked,
        redacao_dada_por: p.redacao_dada_por.clone(),
    })
}

fn extract_from_incisos(
    incisos: &[ArticleInciso],
    inc_raw: &str,
    alinea: Option<&str>,
    prefix: &str,
) -> Result<SubItemMatch, String> {
    let target = normalize_inciso_key(inc_raw);
    let inc = incisos
        .iter()
        .find(|item| normalize_inciso_key(&item.number) == target)
        .ok_or_else(|| format!("Inciso '{}' não encontrado neste dispositivo.", inc_raw.trim()))?;
    if let Some(al_raw) = alinea {
        let al = find_alinea(&inc.alineas, al_raw)?;
        return Ok(SubItemMatch {
            excerpt: format!("{}) {}", al.letter, al.text),
            suffix: format!("{prefix}, inciso {}, alínea '{}'", inc.number, al.letter),
            revoked: inc.revoked || al.revoked,
            redacao_dada_por: al.redacao_dada_por.clone().or_else(|| inc.redacao_dada_por.clone()),
        });
    }
    Ok(SubItemMatch {
        excerpt: format!("{} - {}", inc.number, inc.text),
        suffix: format!("{prefix}, inciso {}", inc.number),
        revoked: inc.revoked,
        redacao_dada_por: inc.redacao_dada_por.clone(),
    })
}

fn find_alinea<'a>(alineas: &'a [ArticleAlinea], raw: &str) -> Result<&'a ArticleAlinea, String> {
    let target = normalize_alinea_key(raw);
    alineas
        .iter()
        .find(|item| normalize_alinea_key(&item.letter) == target)
        .ok_or_else(|| format!("Alínea '{}' não encontrada neste inciso.", raw.trim()))
}

fn build_read_hit(norm: &NormRow, article: &ArticleRow, sub: Option<SubItemMatch>) -> ReadArticleHit {
    let fetched_on_br = format_timestamp_br(article.fetched_at);
    let (excerpt, suffix, sub_revoked, sub_redacao) = unwrap_sub_item(article, sub);
    let revoked = article.revoked || sub_revoked;
    let redacao = sub_redacao.or_else(|| article.redacao_dada_por.clone());
    let warnings = collect_article_warnings(norm, article, revoked, redacao.as_deref());
    let citation = format!(
        "{}, {}{suffix} — consultado em {fetched_on_br}",
        format_norm_citation_prefix(norm),
        article.article_label
    );
    let validity_status = effective_validity_status(norm, revoked);
    ReadArticleHit {
        norm_id: norm.id,
        article_id: article.id,
        norm_urn: norm.urn.clone(),
        norm_code: norm.code.clone(),
        norm_number: norm.number.clone(),
        norm_year: norm.year,
        norm_title: norm.title.clone(),
        article_key: article.article_key.clone(),
        article_label: article.article_label.clone(),
        matched_excerpt: excerpt,
        caput: article.caput.clone(),
        full_text: article.full_text.clone(),
        citation,
        source_url: article.source_url.clone(),
        fetched_at: article.fetched_at.to_string(),
        fetched_on_br,
        validity_status,
        validity_checked_at: norm.validity_checked_at.map(|t| t.to_string()),
        revoked,
        revoked_by: article.revoked_by.clone(),
        redacao_dada_por: redacao,
        warnings,
    }
}

fn unwrap_sub_item(article: &ArticleRow, sub: Option<SubItemMatch>) -> (String, String, bool, Option<String>) {
    match sub {
        Some(m) => (m.excerpt, m.suffix, m.revoked, m.redacao_dada_por),
        None => (article.full_text.clone(), String::new(), false, None),
    }
}

fn effective_validity_status(norm: &NormRow, revoked: bool) -> String {
    if revoked {
        "revogada".to_string()
    } else {
        norm.validity_status.clone()
    }
}

fn collect_article_warnings(norm: &NormRow, article: &ArticleRow, revoked: bool, redacao: Option<&str>) -> Vec<String> {
    let mut warnings = Vec::new();
    if revoked {
        let msg = match article.revoked_by.as_deref() {
            Some(by) => format!("Atenção: dispositivo revogado ({by}). Não utilize como regra vigente."),
            None => "Atenção: dispositivo revogado. Não utilize como regra vigente.".to_string(),
        };
        warnings.push(msg);
    }
    if let Some(by) = redacao {
        warnings.push(format!("Redação dada por {by}."));
    }
    if let Some(norm_warn) = norm_validity_warning_pt(&norm.validity_status) {
        warnings.push(norm_warn.to_string());
    }
    warnings
}

fn format_norm_citation_prefix(norm: &NormRow) -> String {
    let base = format!("Lei {}/{}", norm.number, norm.year);
    if norm.code.eq_ignore_ascii_case(&base) {
        base
    } else {
        format!("{base} ({})", norm.code)
    }
}

fn format_paragraph_label(number: &str) -> String {
    if normalize_paragraph_key(number) == "unico" {
        "Parágrafo único".to_string()
    } else {
        format!("§ {}º", number.trim().trim_end_matches(['º', '°']))
    }
}

fn normalize_paragraph_key(raw: &str) -> String {
    let lower = raw
        .trim()
        .to_lowercase()
        .replace("parágrafo", "")
        .replace("paragrafo", "")
        .replace(['§', 'º', '°', '.'], "");
    let trimmed = lower.trim();
    if trimmed == "único" || trimmed == "unico" {
        "unico".to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize_inciso_key(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .trim_start_matches("inciso")
        .trim()
        .trim_end_matches(['.', '-', ')'])
        .to_ascii_uppercase()
}

fn normalize_alinea_key(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .trim_start_matches("alínea")
        .trim_start_matches("alinea")
        .trim()
        .trim_matches(['\'', '"', ')', '.'])
        .to_string()
}
