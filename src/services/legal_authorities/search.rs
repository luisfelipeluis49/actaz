//! Read-only PostgreSQL Portuguese FTS + identifier search over `legal_authorities` (#215).

use laravel::db::{self, FromRow};
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;

use crate::models::{kind_label_pt, validity_status_label_pt, validity_warning_pt};

pub const DEFAULT_SEARCH_LIMIT: i64 = 10;
pub const MAX_SEARCH_LIMIT: i64 = 20;
pub const MAX_BROWSE_LIMIT: i64 = 100;
pub const MAX_QUERY_CHARS: usize = 500;

#[derive(Clone, Debug, Default)]
pub struct AuthoritySearchFilters {
    pub court: Option<String>,
    pub kind: Option<String>,
    pub validity_status: Option<String>,
    pub limit: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AuthoritySearchHit {
    pub id: i64,
    pub court: String,
    pub kind: String,
    pub kind_label: String,
    pub identifier: String,
    pub title: String,
    pub enunciado: String,
    pub source_url: String,
    pub edition: String,
    pub published_on: String,
    pub validity_status: String,
    pub validity_status_label: String,
    pub validity_checked_at: Option<String>,
    pub retrieved_at: String,
    pub text_sha256: String,
    pub validity_warning: Option<String>,
    pub rank: f64,
}

/// Searches `legal_authorities` with Portuguese full-text search, weighted OR fallback,
/// and exact/substring identifier boost. Limit is clamped to `1..=20`.
pub async fn search_authorities(
    query: &str,
    filters: &AuthoritySearchFilters,
) -> laravel::Result<Vec<AuthoritySearchHit>> {
    let limit = clamp_limit(filters.limit, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT);
    run_search(query, filters, limit).await
}

/// Browses or searches `legal_authorities` for the read-only staff index (up to 100 rows).
pub async fn browse_authorities(
    query: Option<&str>,
    filters: &AuthoritySearchFilters,
) -> laravel::Result<Vec<AuthoritySearchHit>> {
    let limit = clamp_limit(filters.limit, MAX_BROWSE_LIMIT, MAX_BROWSE_LIMIT);
    let trimmed = query.map(str::trim).filter(|s| !s.is_empty());
    match trimmed {
        Some(q) => run_search(q, filters, limit).await,
        None => list_filtered(filters, limit).await,
    }
}

fn clamp_limit(raw: i64, default: i64, max: i64) -> i64 {
    if raw <= 0 { default } else { raw.clamp(1, max) }
}

async fn list_filtered(filters: &AuthoritySearchFilters, limit: i64) -> laravel::Result<Vec<AuthoritySearchHit>> {
    let court = filters.court.as_deref();
    let kind = filters.kind.as_deref();
    let validity_status = filters.validity_status.as_deref();
    let rows: Vec<AuthoritySearchRow> = db::query!(
        "SELECT id, court, kind, identifier, title, enunciado, source_url, edition,
                published_on, validity_status, validity_checked_at, retrieved_at,
                text_sha256, 0.0::double precision AS rank
         FROM legal_authorities
         WHERE ({court}::text IS NULL OR court = {court})
           AND ({kind}::text IS NULL OR kind = {kind})
           AND ({validity_status}::text IS NULL OR validity_status = {validity_status})
         ORDER BY court ASC, kind ASC, identifier ASC
         LIMIT {limit}"
    )
    .select_as::<AuthoritySearchRow>()
    .await?;
    Ok(rows.into_iter().map(row_to_hit).collect())
}

async fn run_search(
    query: &str,
    filters: &AuthoritySearchFilters,
    limit: i64,
) -> laravel::Result<Vec<AuthoritySearchHit>> {
    let trimmed = cap_query(query.trim());
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let ilike = format!("%{}%", escape_ilike(trimmed));
    let or_query = build_or_tsquery(trimmed);
    let court = filters.court.as_deref();
    let kind = filters.kind.as_deref();
    let validity_status = filters.validity_status.as_deref();
    let rows = execute_search_query(trimmed, court, kind, validity_status, &ilike, &or_query, limit).await?;
    Ok(rows.into_iter().map(row_to_hit).collect())
}

fn cap_query(raw: &str) -> &str {
    match raw.char_indices().nth(MAX_QUERY_CHARS) {
        Some((byte_idx, _)) => &raw[..byte_idx],
        None => raw,
    }
}

async fn execute_search_query(
    trimmed: &str,
    court: Option<&str>,
    kind: Option<&str>,
    validity_status: Option<&str>,
    ilike: &str,
    or_query: &str,
    limit: i64,
) -> laravel::Result<Vec<AuthoritySearchRow>> {
    db::query!(
        "WITH q AS (
            SELECT websearch_to_tsquery('portuguese', {trimmed}) AS wq,
                   plainto_tsquery('portuguese', {trimmed}) AS pq,
                   CASE WHEN {or_query} <> '' THEN to_tsquery('portuguese', {or_query}) ELSE ''::tsquery END AS oq
         )
         SELECT a.id, a.court, a.kind, a.identifier, a.title, a.enunciado, a.source_url, a.edition,
                a.published_on, a.validity_status, a.validity_checked_at, a.retrieved_at, a.text_sha256,
                (CASE WHEN lower(a.identifier) = lower({trimmed}) THEN 12.0 WHEN a.identifier ILIKE {ilike} THEN 6.0 ELSE 0.0 END
                 + COALESCE(ts_rank_cd(a.search_vector, q.wq), 0.0) * 3.0
                 + COALESCE(ts_rank_cd(a.search_vector, q.pq), 0.0) * 1.5
                 + COALESCE(ts_rank_cd(a.search_vector, q.oq), 0.0) * 0.75
                 + CASE WHEN a.title ILIKE {ilike} THEN 2.0 ELSE 0.0 END
                 + CASE WHEN a.enunciado ILIKE {ilike} THEN 0.75 ELSE 0.0 END)::double precision AS rank
         FROM legal_authorities a, q
         WHERE ({court}::text IS NULL OR a.court = {court})
           AND ({kind}::text IS NULL OR a.kind = {kind})
           AND ({validity_status}::text IS NULL OR a.validity_status = {validity_status})
           AND (a.search_vector @@ q.wq OR a.search_vector @@ q.pq
                OR (q.oq <> ''::tsquery AND a.search_vector @@ q.oq)
                OR a.identifier ILIKE {ilike} OR a.title ILIKE {ilike}
                OR a.enunciado ILIKE {ilike} OR a.edition ILIKE {ilike})
         ORDER BY rank DESC, a.id ASC
         LIMIT {limit}"
    )
    .select_as::<AuthoritySearchRow>()
    .await
}

fn escape_ilike(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

/// Builds a safe PostgreSQL OR-tsquery (`tok1 | tok2 | ...`) from alphanumeric tokens so
/// natural-language pt-BR questions still retrieve relevant authorities even when one word differs.
fn build_or_tsquery(raw: &str) -> String {
    let mut tokens: Vec<String> = Vec::new();
    for part in raw.split(|c: char| !(c.is_alphabetic() || c.is_ascii_digit())) {
        let lower = part.to_lowercase();
        let is_number = lower.bytes().all(|b| b.is_ascii_digit());
        if lower.is_empty() || (!is_number && lower.chars().count() < 3) {
            continue;
        }
        if !tokens.contains(&lower) {
            tokens.push(lower);
        }
        if tokens.len() >= 12 {
            break;
        }
    }
    tokens.join(" | ")
}

#[derive(FromRow)]
struct AuthoritySearchRow {
    id: i64,
    court: String,
    kind: String,
    identifier: String,
    title: String,
    enunciado: String,
    source_url: String,
    edition: String,
    published_on: Date,
    validity_status: String,
    validity_checked_at: Option<Timestamp>,
    retrieved_at: Timestamp,
    text_sha256: String,
    rank: f64,
}

fn row_to_hit(row: AuthoritySearchRow) -> AuthoritySearchHit {
    let kind_label = kind_label_pt(&row.kind).to_string();
    let validity_status_label = validity_status_label_pt(&row.validity_status).to_string();
    let validity_warning = validity_warning_pt(&row.validity_status).map(str::to_string);

    AuthoritySearchHit {
        id: row.id,
        court: row.court,
        kind: row.kind,
        kind_label,
        identifier: row.identifier,
        title: row.title,
        enunciado: row.enunciado,
        source_url: row.source_url,
        edition: row.edition,
        published_on: row.published_on.to_string(),
        validity_status: row.validity_status,
        validity_status_label,
        validity_checked_at: row.validity_checked_at.map(|t| t.to_string()),
        retrieved_at: row.retrieved_at.to_string(),
        text_sha256: row.text_sha256,
        validity_warning,
        rank: row.rank,
    }
}
