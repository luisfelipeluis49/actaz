//! DJEN party-name and custom-term watchlist monitoring (#217).
//!
//! Queries run through the same [`PublicationSource`] trait and process-wide `DJEN_LIMITER` as
//! targeted OAB/CNJ imports, but results are staged in `publication_watchlist_hits` with
//! `status = 'pending_review'` and `homonym_warning = true`. Linking to a case or contact always
//! requires explicit human homonym confirmation; cases and deadlines are never auto-created.

pub mod lifecycle;
pub mod review;

use laravel::db::{self, FromRow};
use laravel::model::create;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use super::{PublicationSource, RawPublication, SourceQuery, html_to_text};
use crate::models::publication_watchlist::{HIT_RETENTION_DAYS, KIND_CONTACT, KIND_CUSTOM_TERM, MIN_TERM_CHARS};
use crate::models::{Firm, PublicationImportRun};

const EXCERPT_MAX_CHARS: usize = 500;
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WatchlistImportSummary {
    pub queries: u32,
    pub failed_queries: u32,
    pub items_seen: u32,
    pub hits_inserted: u32,
}

#[derive(FromRow)]
struct ActiveWatchlistRow {
    id: i64,
    kind: String,
    contact_id: Option<i64>,
    term: String,
}

/// Runs watchlist queries for every firm, one firm at a time.
pub async fn import_watchlist_all_firms(
    source: &dyn PublicationSource,
    from: Date,
    to: Date,
) -> laravel::Result<WatchlistImportSummary> {
    let firms = Firm::query().order_by(Firm::id.asc()).get().await?;
    let mut total = WatchlistImportSummary::default();
    for firm in firms {
        let one = import_watchlist_for_firm(firm.id, source, from, to).await?;
        total.queries += one.queries;
        total.failed_queries += one.failed_queries;
        total.items_seen += one.items_seen;
        total.hits_inserted += one.hits_inserted;
    }
    Ok(total)
}

/// Runs active watchlist entries for one firm and stages hits as `pending_review` (idempotent).
pub async fn import_watchlist_for_firm(
    firm_id: i64,
    source: &dyn PublicationSource,
    from: Date,
    to: Date,
) -> laravel::Result<WatchlistImportSummary> {
    let entries = load_active_entries(firm_id).await?;
    let mut summary = WatchlistImportSummary::default();

    for entry in entries {
        let Some(query) = build_query(&entry, from, to) else {
            continue;
        };
        summary.queries += 1;
        run_watchlist_query(firm_id, source, &entry, &query, &mut summary).await?;
    }

    Ok(summary)
}

/// Deletes expired unlinked/dismissed/expired watchlist hits, keeping `linked` hits for case retention.
pub async fn purge_expired_hits(now: Timestamp) -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM publication_watchlist_hits
         WHERE status IN ('pending_review', 'dismissed', 'expired')
           AND expires_at <= {now}"
    )
    .delete()
    .await
}

/// Plain-text snippet truncated cleanly on a character boundary for human homonym review.
pub fn build_excerpt(raw_html: &str) -> String {
    let plain = html_to_text(raw_html);
    if plain.chars().count() <= EXCERPT_MAX_CHARS {
        return plain;
    }
    let truncated: String = plain.chars().take(EXCERPT_MAX_CHARS - 1).collect();
    format!("{}…", truncated.trim_end())
}

async fn load_active_entries(firm_id: i64) -> laravel::Result<Vec<ActiveWatchlistRow>> {
    db::query!(
        "SELECT w.id, w.kind, w.contact_id, w.term
         FROM publication_watchlists w
         LEFT JOIN contacts c ON c.firm_id = w.firm_id AND c.id = w.contact_id
         WHERE w.firm_id = {firm_id}
           AND w.active = TRUE
           AND (
               (w.kind = 'contact' AND c.id IS NOT NULL AND c.anonymized_at IS NULL)
               OR w.kind = 'custom_term'
           )
         ORDER BY w.id ASC"
    )
    .select_as::<ActiveWatchlistRow>()
    .await
}

fn build_query(entry: &ActiveWatchlistRow, from: Date, to: Date) -> Option<SourceQuery> {
    let trimmed = entry.term.trim();
    if trimmed.chars().count() < MIN_TERM_CHARS {
        return None;
    }
    match entry.kind.as_str() {
        KIND_CONTACT => Some(SourceQuery::ByPartyName {
            name: trimmed.to_string(),
            from,
            to,
        }),
        KIND_CUSTOM_TERM => Some(SourceQuery::ByCustomTerm {
            term: trimmed.to_string(),
            from,
            to,
        }),
        _ => None,
    }
}

async fn run_watchlist_query(
    firm_id: i64,
    source: &dyn PublicationSource,
    entry: &ActiveWatchlistRow,
    query: &SourceQuery,
    summary: &mut WatchlistImportSummary,
) -> laravel::Result<()> {
    let started_at = laravel::now().timestamp();
    let result = source.fetch(query).await;
    let mut seen: u32 = 0;
    let mut inserted: u32 = 0;

    let outcome = match result {
        Ok(fetched) => {
            (seen, inserted) = stage_fetched_items(firm_id, source.key(), entry, &fetched.items).await?;
            (fetched.http_status, fetched.requests, None)
        }
        Err(error) => {
            summary.failed_queries += 1;
            (error.http_status, 0, Some(error.to_string()))
        }
    };

    summary.items_seen += seen;
    summary.hits_inserted += inserted;
    record_import_run(firm_id, source.key(), query, started_at, outcome, seen, inserted).await
}

async fn stage_fetched_items(
    firm_id: i64,
    source_key: &str,
    entry: &ActiveWatchlistRow,
    items: &[RawPublication],
) -> laravel::Result<(u32, u32)> {
    let mut seen: u32 = 0;
    let mut inserted: u32 = 0;
    for item in items {
        seen += 1;
        if stage_hit(firm_id, source_key, entry, item).await? {
            inserted += 1;
        }
    }
    Ok((seen, inserted))
}

fn sanitize_source_url(url: Option<&str>) -> Option<&str> {
    let trimmed = url?.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed)
    } else {
        None
    }
}

async fn stage_hit(
    firm_id: i64,
    source_key: &str,
    entry: &ActiveWatchlistRow,
    item: &RawPublication,
) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let expires_at = Timestamp::from_second(now.as_second() + HIT_RETENTION_DAYS * SECONDS_PER_DAY).unwrap_or(now);
    let excerpt = build_excerpt(&item.text);
    let source_url = sanitize_source_url(item.source_url.as_deref());
    let tribunal = if item.tribunal.trim().is_empty() {
        None
    } else {
        Some(item.tribunal.as_str())
    };
    let inserted_id = db::query!(
        "INSERT INTO publication_watchlist_hits
            (firm_id, watchlist_id, contact_id, legal_case_id, source, source_id, tribunal,
             case_number, availability_date, matched_term, excerpt, source_url, status,
             homonym_warning, homonym_confirmed, expires_at, revision, created_at, updated_at)
         VALUES
            ({firm_id}, {entry.id}, {entry.contact_id}, NULL, {source_key}, {item.source_id},
             {tribunal}, {item.case_number}, {item.availability_date}, {entry.term}, {excerpt},
             {source_url}, 'pending_review', TRUE, FALSE, {expires_at}, 1, {now}, {now})
         ON CONFLICT (firm_id, watchlist_id, source, source_id) DO NOTHING
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(inserted_id.is_some())
}

async fn record_import_run(
    firm_id: i64,
    source_key: &str,
    query: &SourceQuery,
    started_at: Timestamp,
    (http_status, requests, error): (Option<u16>, u32, Option<String>),
    seen: u32,
    inserted: u32,
) -> laravel::Result<()> {
    let (from, to) = query.range();
    create!(PublicationImportRun {
        firm_id,
        source: source_key,
        query_kind: query.kind(),
        query_key: query.redacted_key(),
        date_from: from,
        date_to: to,
        started_at,
        finished_at: Some(laravel::now().timestamp()),
        http_status: http_status.map(i32::from),
        requests: i32::try_from(requests).unwrap_or(i32::MAX),
        items_seen: i32::try_from(seen).unwrap_or(i32::MAX),
        items_kept: i32::try_from(inserted).unwrap_or(i32::MAX),
        items_new: i32::try_from(inserted).unwrap_or(i32::MAX),
        items_changed: 0,
        items_cancelled: 0,
        error,
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::sanitize_source_url;

    #[test]
    fn sanitize_source_url_allows_only_http_and_https() {
        assert_eq!(
            sanitize_source_url(Some(" https://example.invalid/pub ")),
            Some("https://example.invalid/pub")
        );
        assert_eq!(
            sanitize_source_url(Some("http://example.invalid/pub")),
            Some("http://example.invalid/pub")
        );
        assert_eq!(sanitize_source_url(Some("javascript:alert(1)")), None);
        assert_eq!(sanitize_source_url(Some("data:text/html,<h1>x</h1>")), None);
        assert_eq!(sanitize_source_url(Some("   ")), None);
        assert_eq!(sanitize_source_url(None), None);
    }
}
