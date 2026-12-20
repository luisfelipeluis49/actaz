//! Transactional upsert and SHA-256 / validity-status change detection (#215, ADR 0080).

use laravel::db::{self, FromRow};
use serde::Serialize;

use super::provenance::{ValidatedAuthority, validate_authority_input};
use super::{AuthorityError, AuthorityImportRecord, LegalAuthoritySource};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    pub inserted: usize,
    pub text_updated: usize,
    pub status_updated: usize,
    pub both_updated: usize,
    pub unchanged: usize,
    pub rejected: usize,
}

#[derive(Debug, FromRow)]
struct InsertedId {
    #[allow(dead_code)]
    id: i64,
}

#[derive(Debug, FromRow)]
struct ExistingRow {
    id: i64,
    enunciado: String,
    text_sha256: String,
    validity_status: String,
}

enum UpsertOutcome {
    Inserted,
    TextUpdated,
    StatusUpdated,
    BothUpdated,
    Unchanged,
}

/// Fetches from `source` and applies all validated records transactionally.
pub async fn sync_from_source(source: &dyn LegalAuthoritySource) -> Result<SyncReport, AuthorityError> {
    let records = source.fetch().await?;
    sync_from_records(&records).await
}

/// Validates and upserts `records`, recording a `legal_authority_revisions` row whenever
/// `text_sha256` or `validity_status` changes on an existing `(court, kind, identifier)`.
pub async fn sync_from_records(records: &[AuthorityImportRecord]) -> Result<SyncReport, AuthorityError> {
    let mut report = SyncReport::default();
    for rec in records {
        let Ok(valid) = validate_authority_input(rec) else {
            report.rejected += 1;
            continue;
        };
        let outcome = upsert_single(&valid).await?;
        record_outcome(&mut report, outcome);
    }
    Ok(report)
}

fn record_outcome(report: &mut SyncReport, outcome: UpsertOutcome) {
    match outcome {
        UpsertOutcome::Inserted => report.inserted += 1,
        UpsertOutcome::TextUpdated => report.text_updated += 1,
        UpsertOutcome::StatusUpdated => report.status_updated += 1,
        UpsertOutcome::BothUpdated => report.both_updated += 1,
        UpsertOutcome::Unchanged => report.unchanged += 1,
    }
}

async fn upsert_single(valid: &ValidatedAuthority) -> Result<UpsertOutcome, AuthorityError> {
    db::transaction(async |tx| {
        if try_insert_authority(tx, valid).await? {
            return Ok(UpsertOutcome::Inserted);
        }
        let existing = lock_existing(tx, &valid.court, &valid.kind, &valid.identifier)
            .await?
            .ok_or_else(|| laravel::Error::msg("registro de autoridade ausente após conflito de inserção"))?;
        update_existing(tx, &existing, valid).await
    })
    .await
    .map_err(AuthorityError::from)
}

async fn lock_existing(
    tx: &mut db::Transaction<'_>,
    court: &str,
    kind: &str,
    identifier: &str,
) -> laravel::Result<Option<ExistingRow>> {
    tx.query(
        "SELECT id, enunciado, text_sha256, validity_status
         FROM legal_authorities
         WHERE court = $1 AND kind = $2 AND identifier = $3
         FOR UPDATE",
    )
    .bind(court)
    .bind(kind)
    .bind(identifier)
    .select_one_as::<ExistingRow>()
    .await
}

async fn try_insert_authority(tx: &mut db::Transaction<'_>, v: &ValidatedAuthority) -> laravel::Result<bool> {
    let inserted = tx
        .query(
            "INSERT INTO legal_authorities (
                court, kind, identifier, title, enunciado, source_url, edition,
                published_on, validity_status, validity_checked_at, retrieved_at, text_sha256
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             ON CONFLICT (court, kind, identifier) DO NOTHING
             RETURNING id",
        )
        .bind(&v.court)
        .bind(&v.kind)
        .bind(&v.identifier)
        .bind(&v.title)
        .bind(&v.enunciado)
        .bind(&v.source_url)
        .bind(&v.edition)
        .bind(v.published_on)
        .bind(&v.validity_status)
        .bind(v.validity_checked_at)
        .bind(v.retrieved_at)
        .bind(&v.text_sha256)
        .select_one_as::<InsertedId>()
        .await?;
    Ok(inserted.is_some())
}

async fn update_existing(
    tx: &mut db::Transaction<'_>,
    existing: &ExistingRow,
    v: &ValidatedAuthority,
) -> laravel::Result<UpsertOutcome> {
    apply_authority_update(tx, existing.id, v).await?;
    let text_changed = existing.text_sha256 != v.text_sha256;
    let status_changed = existing.validity_status != v.validity_status;
    let Some((change_kind, outcome)) = classify_change(text_changed, status_changed) else {
        return Ok(UpsertOutcome::Unchanged);
    };
    insert_revision(tx, existing, v, change_kind).await?;
    Ok(outcome)
}

fn classify_change(text_changed: bool, status_changed: bool) -> Option<(&'static str, UpsertOutcome)> {
    match (text_changed, status_changed) {
        (true, true) => Some(("both", UpsertOutcome::BothUpdated)),
        (true, false) => Some(("text_changed", UpsertOutcome::TextUpdated)),
        (false, true) => Some(("status_changed", UpsertOutcome::StatusUpdated)),
        (false, false) => None,
    }
}

async fn apply_authority_update(tx: &mut db::Transaction<'_>, id: i64, v: &ValidatedAuthority) -> laravel::Result<()> {
    tx.query(
        "UPDATE legal_authorities
         SET title = $1, enunciado = $2, source_url = $3, edition = $4,
             published_on = $5, validity_status = $6, validity_checked_at = $7,
             retrieved_at = $8, text_sha256 = $9, updated_at = NOW()
         WHERE id = $10",
    )
    .bind(&v.title)
    .bind(&v.enunciado)
    .bind(&v.source_url)
    .bind(&v.edition)
    .bind(v.published_on)
    .bind(&v.validity_status)
    .bind(v.validity_checked_at)
    .bind(v.retrieved_at)
    .bind(&v.text_sha256)
    .bind(id)
    .statement()
    .await?;
    Ok(())
}

async fn insert_revision(
    tx: &mut db::Transaction<'_>,
    existing: &ExistingRow,
    v: &ValidatedAuthority,
    change_kind: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO legal_authority_revisions (
            legal_authority_id, previous_enunciado, new_enunciado,
            previous_sha256, new_sha256, previous_status, new_status,
            change_kind, source_url, detected_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW())",
    )
    .bind(existing.id)
    .bind(&existing.enunciado)
    .bind(&v.enunciado)
    .bind(&existing.text_sha256)
    .bind(&v.text_sha256)
    .bind(&existing.validity_status)
    .bind(&v.validity_status)
    .bind(change_kind)
    .bind(&v.source_url)
    .statement()
    .await?;
    Ok(())
}
