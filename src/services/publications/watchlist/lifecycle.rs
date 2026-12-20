//! LGPD lifecycle hooks for publication watchlists and staged hits (#217, AGENTS.md §10):
//! contact erasure, contact merge, LGPD data-subject export, and member removal.

use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;

/// Linked, non-sealed watchlist hit included in a contact's LGPD Art. 18 export package.
/// Unverified (`pending_review`), `dismissed`, and `expired` hits are strictly excluded so
/// third-party homonyms are never disclosed to the data subject.
#[derive(Serialize, FromRow)]
pub struct ExportedWatchlistHit {
    pub id: i64,
    pub source: String,
    pub tribunal: Option<String>,
    pub case_number: Option<String>,
    pub availability_date: Date,
    pub matched_term: String,
    pub excerpt: String,
    pub legal_case_id: Option<i64>,
    pub reviewed_at: Option<i64>,
}

/// Deletes watchlists and contact-linked hits when a contact is erased (or anonymized).
pub async fn erase_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!(
        "DELETE FROM publication_watchlist_hits
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .delete()
    .await?;
    db::query!(
        "DELETE FROM publication_watchlists
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .delete()
    .await?;
    Ok(())
}

/// Transaction-scoped contact erasure for partial anonymization flows.
pub async fn erase_for_contact_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "DELETE FROM publication_watchlist_hits
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .delete()
    .await?;
    tx.query(
        "DELETE FROM publication_watchlists
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .delete()
    .await?;
    Ok(())
}

/// Re-points watchlists and hits from `source_id` to `target_id` during contact merge,
/// deduplicating any `(firm_id, contact_id)` watchlist entry cleanly.
pub async fn merge_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_id: i64,
    target_id: i64,
) -> laravel::Result<u64> {
    let moved_watchlists = merge_watchlist_rows(tx, firm_id, source_id, target_id).await?;
    tx.query(
        "UPDATE publication_watchlist_hits
         SET contact_id = $3, updated_at = NOW()
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(source_id)
    .bind(target_id)
    .update()
    .await?;

    Ok(moved_watchlists)
}

async fn merge_watchlist_rows(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_id: i64,
    target_id: i64,
) -> laravel::Result<u64> {
    let source_wl = watchlist_id_for_contact(tx, firm_id, source_id).await?;
    let target_wl = watchlist_id_for_contact(tx, firm_id, target_id).await?;

    match (source_wl, target_wl) {
        (Some(src_wl), Some(dst_wl)) => {
            repoint_duplicate_watchlist_hits(tx, firm_id, src_wl, dst_wl).await?;
            tx.query("DELETE FROM publication_watchlists WHERE firm_id = $1 AND id = $2")
                .bind(firm_id)
                .bind(src_wl)
                .delete()
                .await?;
            Ok(0)
        }
        (Some(src_wl), None) => {
            tx.query(
                "UPDATE publication_watchlists
                 SET contact_id = $3, updated_at = NOW()
                 WHERE firm_id = $1 AND id = $2",
            )
            .bind(firm_id)
            .bind(src_wl)
            .bind(target_id)
            .update()
            .await
        }
        _ => Ok(0),
    }
}

/// Exports only verified (`status = 'linked'`) hits for `contact_id`, excluding sealed/confidential cases
/// and excluding unverified homonym candidates.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedWatchlistHit>> {
    db::query!(
        "SELECT h.id, h.source, h.tribunal, h.case_number, h.availability_date,
                h.matched_term, h.excerpt, h.legal_case_id,
                EXTRACT(EPOCH FROM h.reviewed_at)::bigint AS reviewed_at
         FROM publication_watchlist_hits h
         LEFT JOIN legal_cases lc ON lc.firm_id = h.firm_id AND lc.id = h.legal_case_id
         WHERE h.firm_id = {firm_id}
           AND h.contact_id = {contact_id}
           AND h.status = 'linked'
           AND (h.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'))
         ORDER BY h.availability_date ASC, h.id ASC"
    )
    .select_as::<ExportedWatchlistHit>()
    .await
}

/// Clears user references when a firm member is removed.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE publication_watchlists
         SET created_by_user_id = NULL, updated_at = NOW()
         WHERE firm_id = {firm_id} AND created_by_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE publication_watchlist_hits
         SET reviewed_by_user_id = NULL, updated_at = NOW()
         WHERE firm_id = {firm_id} AND reviewed_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn watchlist_id_for_contact(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "SELECT id FROM publication_watchlists
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .scalar::<i64>()
    .await
}

async fn delete_superseded_target_hits(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_wl: i64,
    target_wl: i64,
) -> laravel::Result<()> {
    tx.query(
        "DELETE FROM publication_watchlist_hits t
         WHERE t.firm_id = $1 AND t.watchlist_id = $3 AND t.status <> 'linked'
           AND EXISTS (
               SELECT 1 FROM publication_watchlist_hits s
               WHERE s.firm_id = t.firm_id AND s.watchlist_id = $2
                 AND s.source = t.source AND s.source_id = t.source_id
                 AND s.status = 'linked'
           )",
    )
    .bind(firm_id)
    .bind(source_wl)
    .bind(target_wl)
    .delete()
    .await?;
    Ok(())
}

async fn repoint_duplicate_watchlist_hits(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_wl: i64,
    target_wl: i64,
) -> laravel::Result<()> {
    delete_superseded_target_hits(tx, firm_id, source_wl, target_wl).await?;
    tx.query(
        "DELETE FROM publication_watchlist_hits s
         WHERE s.firm_id = $1 AND s.watchlist_id = $2
           AND EXISTS (
               SELECT 1 FROM publication_watchlist_hits t
               WHERE t.firm_id = s.firm_id AND t.watchlist_id = $3
                 AND t.source = s.source AND t.source_id = s.source_id
           )",
    )
    .bind(firm_id)
    .bind(source_wl)
    .bind(target_wl)
    .delete()
    .await?;

    tx.query(
        "UPDATE publication_watchlist_hits
         SET watchlist_id = $3, updated_at = NOW()
         WHERE firm_id = $1 AND watchlist_id = $2",
    )
    .bind(firm_id)
    .bind(source_wl)
    .bind(target_wl)
    .update()
    .await?;
    Ok(())
}
