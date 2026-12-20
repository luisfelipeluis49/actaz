//! PII-free norm search and exact article/paragraph/inciso/alínea lookup (#216, ADR 0081).

use laravel::db::{self, FromRow};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{norm_type_label_pt, norm_validity_label_pt, norm_validity_warning_pt};
use crate::services::pii_redaction::recognizers::find_spans;
use crate::support::i18n::format_date_br;

use super::LegislationError;

mod article;

pub use article::{ReadArticleHit, ReadArticleOutcome, ReadArticleRequest, read_article};

pub const MAX_QUERY_CHARS: usize = 200;
const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 100;

#[derive(Clone, Debug, Default)]
pub struct NormSearchFilters {
    pub norm_type: Option<String>,
    pub validity_status: Option<String>,
    pub limit: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct NormSearchHit {
    pub id: i64,
    pub urn: String,
    pub norm_type: String,
    pub norm_type_label: String,
    pub code: String,
    pub number: String,
    pub year: i32,
    pub title: String,
    pub ementa: String,
    pub source_url: String,
    pub content_sha256: String,
    pub validity_status: String,
    pub validity_status_label: String,
    pub validity_checked_at: Option<String>,
    pub fetched_at: String,
    pub fetched_on_br: String,
    pub validity_warning: Option<String>,
}

#[derive(Debug, FromRow)]
pub(super) struct NormRow {
    pub id: i64,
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
}

/// Returns `true` when `text` contains any recognized personal/process identifier (CPF, CNPJ, CNJ, OAB, email, phone).
pub fn contains_client_pii(text: &str) -> bool {
    !find_spans(text).is_empty()
}

/// Searches `federal_norms` by code, number, title, or ementa. Rejects queries > 200 chars or containing PII.
pub async fn search_norms(
    query: &str,
    norm_type: Option<&str>,
    limit: i64,
) -> Result<Vec<NormSearchHit>, LegislationError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.chars().count() > MAX_QUERY_CHARS {
        return Err(LegislationError::QueryTooLong(MAX_QUERY_CHARS));
    }
    if contains_client_pii(trimmed) {
        return Err(LegislationError::PiiInQuery);
    }
    let filters = NormSearchFilters {
        norm_type: norm_type.map(str::to_string),
        validity_status: None,
        limit: clamp_limit(limit),
    };
    browse_norms(Some(trimmed), &filters).await
}

/// Browses or filters `federal_norms` for the read-only staff index view.
pub async fn browse_norms(
    query: Option<&str>,
    filters: &NormSearchFilters,
) -> Result<Vec<NormSearchHit>, LegislationError> {
    let q = query.map(str::trim).unwrap_or("");
    let limit = clamp_limit(filters.limit);
    let rows = if q.is_empty() {
        query_browse_all(filters, limit).await?
    } else {
        query_search_ranked(q, filters, limit).await?
    };
    Ok(rows.into_iter().map(norm_row_to_hit).collect())
}

async fn query_browse_all(filters: &NormSearchFilters, limit: i64) -> Result<Vec<NormRow>, LegislationError> {
    let norm_type = filters.norm_type.as_deref();
    let validity_status = filters.validity_status.as_deref();
    db::query!(
        "SELECT id, urn, norm_type, code, number, year, title, ementa, source_url,
                content_sha256, validity_status, validity_checked_at, fetched_at
         FROM federal_norms
         WHERE ({norm_type}::text IS NULL OR norm_type = {norm_type})
           AND ({validity_status}::text IS NULL OR validity_status = {validity_status})
         ORDER BY year DESC, code ASC, id ASC
         LIMIT {limit}"
    )
    .select_as::<NormRow>()
    .await
    .map_err(LegislationError::from)
}

async fn query_search_ranked(
    q: &str,
    filters: &NormSearchFilters,
    limit: i64,
) -> Result<Vec<NormRow>, LegislationError> {
    let like = format!("%{}%", escape_like_pattern(&q.to_lowercase()));
    let norm_type = filters.norm_type.as_deref();
    let validity_status = filters.validity_status.as_deref();
    db::query!(
        "SELECT id, urn, norm_type, code, number, year, title, ementa, source_url,
                content_sha256, validity_status, validity_checked_at, fetched_at
         FROM federal_norms
         WHERE ({norm_type}::text IS NULL OR norm_type = {norm_type})
           AND ({validity_status}::text IS NULL OR validity_status = {validity_status})
           AND (
               search_vector @@ websearch_to_tsquery('portuguese', {q})
               OR lower(code) LIKE {like} ESCAPE '!'
               OR lower(number) LIKE {like} ESCAPE '!'
               OR lower(title) LIKE {like} ESCAPE '!'
               OR lower(urn) LIKE {like} ESCAPE '!'
           )
         ORDER BY
           CASE WHEN lower(code) = lower({q}) OR lower(urn) = lower({q}) THEN 0 ELSE 1 END ASC,
           ts_rank_cd(search_vector, websearch_to_tsquery('portuguese', {q})) DESC,
           year DESC,
           id ASC
         LIMIT {limit}"
    )
    .select_as::<NormRow>()
    .await
    .map_err(LegislationError::from)
}

fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '!' | '%' | '_') {
            out.push('!');
        }
        out.push(ch);
    }
    out
}

pub(super) async fn resolve_norm(norm_ref: &str) -> Result<Option<NormRow>, LegislationError> {
    let trimmed = norm_ref.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let lower = trimmed.to_lowercase();
    let stripped = strip_norm_prefix(&lower);
    let (num_part, year_part) = split_number_year(stripped);
    db::query!(
        "SELECT id, urn, norm_type, code, number, year, title, ementa, source_url,
                content_sha256, validity_status, validity_checked_at, fetched_at
         FROM federal_norms
         WHERE lower(urn) = {lower}
            OR lower(code) = {lower}
            OR lower(number) = {stripped}
            OR (lower(number) = {num_part} AND ({year_part}::int IS NULL OR year = {year_part}))
         ORDER BY id ASC
         LIMIT 1"
    )
    .select_one_as::<NormRow>()
    .await
    .map_err(LegislationError::from)
}

fn strip_norm_prefix(lower: &str) -> &str {
    for prefix in [
        "lei complementar nº ",
        "lei complementar n. ",
        "lei complementar ",
        "lei ordinária nº ",
        "lei ordinária ",
        "lei nº ",
        "lei n. ",
        "lei ",
        "decreto-lei nº ",
        "decreto-lei ",
        "decreto nº ",
        "decreto ",
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return rest.trim();
        }
    }
    lower
}

fn split_number_year(s: &str) -> (&str, Option<i32>) {
    match s.split_once('/') {
        Some((num, yr)) => (num.trim(), yr.trim().parse::<i32>().ok()),
        None => (s, None),
    }
}

pub fn format_timestamp_br(ts: Timestamp) -> String {
    let zoned = ts
        .in_tz("America/Sao_Paulo")
        .or_else(|_| ts.in_tz("UTC"))
        .expect("UTC timezone available");
    format_date_br(zoned.date())
}

fn norm_row_to_hit(row: NormRow) -> NormSearchHit {
    let norm_type_label = norm_type_label_pt(&row.norm_type).to_string();
    let validity_status_label = norm_validity_label_pt(&row.validity_status).to_string();
    let validity_warning = norm_validity_warning_pt(&row.validity_status).map(str::to_string);
    let fetched_on_br = format_timestamp_br(row.fetched_at);
    NormSearchHit {
        id: row.id,
        urn: row.urn,
        norm_type: row.norm_type,
        norm_type_label,
        code: row.code,
        number: row.number,
        year: row.year,
        title: row.title,
        ementa: row.ementa,
        source_url: row.source_url,
        content_sha256: row.content_sha256,
        validity_status: row.validity_status,
        validity_status_label,
        validity_checked_at: row.validity_checked_at.map(|t| t.to_string()),
        fetched_at: row.fetched_at.to_string(),
        fetched_on_br,
        validity_warning,
    }
}

fn clamp_limit(limit: i64) -> i64 {
    if limit <= 0 {
        DEFAULT_LIMIT
    } else {
        limit.min(MAX_LIMIT)
    }
}
