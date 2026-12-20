//! Transactional upsert and amendment/revocation detection (#216, ADR 0081).

use laravel::db::{self, FromRow};
use serde::Serialize;
use serde_json::Value;

use super::provenance::{ValidatedArticle, ValidatedNorm, validate_norm_import};
use super::{FederalLegislationSource, LegislationError, NormImportRecord};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    pub norms_inserted: usize,
    pub norms_updated: usize,
    pub norms_unchanged: usize,
    pub articles_added: usize,
    pub articles_amended: usize,
    pub articles_revoked: usize,
    pub articles_unchanged: usize,
    pub rejected_quality: usize,
    pub rejected_provenance: usize,
}

#[derive(Debug, FromRow)]
struct IdRow {
    id: i64,
}

#[derive(Debug, FromRow)]
struct ExistingNorm {
    id: i64,
    content_sha256: String,
    validity_status: String,
}

#[derive(Debug, FromRow)]
struct ExistingArticle {
    id: i64,
    content_sha256: String,
    revoked: bool,
    revoked_by: Option<String>,
    redacao_dada_por: Option<String>,
}

struct RevisionEntry<'a> {
    norm_id: i64,
    article_key: Option<&'a str>,
    change_kind: &'static str,
    previous_sha256: Option<&'a str>,
    new_sha256: &'a str,
    redacao_dada_por: Option<&'a str>,
    revoked_by: Option<&'a str>,
    source_url: &'a str,
}

/// Fetches records from `source` and applies all validated norms and articles transactionally.
pub async fn sync_from_source(source: &dyn FederalLegislationSource) -> Result<SyncReport, LegislationError> {
    let records = source.fetch().await?;
    sync_from_records(&records).await
}

/// Validates and upserts `records`, recording immutable `federal_norm_revisions` rows for changes.
pub async fn sync_from_records(records: &[NormImportRecord]) -> Result<SyncReport, LegislationError> {
    let mut report = SyncReport::default();
    for rec in records {
        match validate_norm_import(rec) {
            Ok(valid) => upsert_norm_and_articles(&valid, &mut report).await?,
            Err(LegislationError::TextQuality(_)) => report.rejected_quality += 1,
            Err(_) => report.rejected_provenance += 1,
        }
    }
    Ok(report)
}

async fn upsert_norm_and_articles(valid: &ValidatedNorm, report: &mut SyncReport) -> Result<(), LegislationError> {
    let delta = db::transaction(async |tx| {
        let mut local = SyncReport::default();
        let (norm_id, norm_is_new) = upsert_norm(tx, valid, &mut local).await?;
        for art in &valid.articles {
            upsert_article(tx, norm_id, norm_is_new, art, &mut local).await?;
        }
        Ok::<SyncReport, laravel::Error>(local)
    })
    .await
    .map_err(LegislationError::from)?;
    merge_report(report, &delta);
    Ok(())
}

fn merge_report(dst: &mut SyncReport, delta: &SyncReport) {
    dst.norms_inserted += delta.norms_inserted;
    dst.norms_updated += delta.norms_updated;
    dst.norms_unchanged += delta.norms_unchanged;
    dst.articles_added += delta.articles_added;
    dst.articles_amended += delta.articles_amended;
    dst.articles_revoked += delta.articles_revoked;
    dst.articles_unchanged += delta.articles_unchanged;
}

async fn upsert_norm(
    tx: &mut db::Transaction<'_>,
    v: &ValidatedNorm,
    report: &mut SyncReport,
) -> laravel::Result<(i64, bool)> {
    if let Some(id) = try_insert_norm(tx, v).await? {
        report.norms_inserted += 1;
        return Ok((id, true));
    }
    let existing = lock_existing_norm(tx, &v.urn)
        .await?
        .ok_or_else(|| laravel::Error::msg("norma ausente após conflito de inserção"))?;
    apply_norm_update(tx, existing.id, v).await?;
    if existing.content_sha256 != v.content_sha256 || existing.validity_status != v.validity_status {
        insert_revision(
            tx,
            &RevisionEntry {
                norm_id: existing.id,
                article_key: None,
                change_kind: "norm_updated",
                previous_sha256: Some(&existing.content_sha256),
                new_sha256: &v.content_sha256,
                redacao_dada_por: None,
                revoked_by: None,
                source_url: &v.source_url,
            },
        )
        .await?;
        report.norms_updated += 1;
    } else {
        report.norms_unchanged += 1;
    }
    Ok((existing.id, false))
}

async fn try_insert_norm(tx: &mut db::Transaction<'_>, v: &ValidatedNorm) -> laravel::Result<Option<i64>> {
    let row = tx
        .query(
            "INSERT INTO federal_norms (
                urn, norm_type, code, number, year, title, ementa, source_url,
                content_sha256, validity_status, validity_checked_at, fetched_at
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             ON CONFLICT (urn) DO NOTHING
             RETURNING id",
        )
        .bind(&v.urn)
        .bind(&v.norm_type)
        .bind(&v.code)
        .bind(&v.number)
        .bind(v.year)
        .bind(&v.title)
        .bind(&v.ementa)
        .bind(&v.source_url)
        .bind(&v.content_sha256)
        .bind(&v.validity_status)
        .bind(v.validity_checked_at)
        .bind(v.fetched_at)
        .select_one_as::<IdRow>()
        .await?;
    Ok(row.map(|r| r.id))
}

async fn lock_existing_norm(tx: &mut db::Transaction<'_>, urn: &str) -> laravel::Result<Option<ExistingNorm>> {
    tx.query(
        "SELECT id, content_sha256, validity_status
         FROM federal_norms
         WHERE urn = $1
         FOR UPDATE",
    )
    .bind(urn)
    .select_one_as::<ExistingNorm>()
    .await
}

async fn apply_norm_update(tx: &mut db::Transaction<'_>, id: i64, v: &ValidatedNorm) -> laravel::Result<()> {
    tx.query(
        "UPDATE federal_norms
         SET norm_type = $1, code = $2, number = $3, year = $4, title = $5, ementa = $6,
             source_url = $7, content_sha256 = $8, validity_status = $9,
             validity_checked_at = $10, fetched_at = $11, updated_at = NOW()
         WHERE id = $12",
    )
    .bind(&v.norm_type)
    .bind(&v.code)
    .bind(&v.number)
    .bind(v.year)
    .bind(&v.title)
    .bind(&v.ementa)
    .bind(&v.source_url)
    .bind(&v.content_sha256)
    .bind(&v.validity_status)
    .bind(v.validity_checked_at)
    .bind(v.fetched_at)
    .bind(id)
    .statement()
    .await?;
    Ok(())
}

async fn upsert_article(
    tx: &mut db::Transaction<'_>,
    norm_id: i64,
    norm_is_new: bool,
    art: &ValidatedArticle,
    report: &mut SyncReport,
) -> laravel::Result<()> {
    let paragraphs_json = serde_json::to_value(&art.paragraphs).unwrap_or_else(|_| Value::Array(Vec::new()));
    let incisos_json = serde_json::to_value(&art.incisos).unwrap_or_else(|_| Value::Array(Vec::new()));
    if try_insert_article(tx, norm_id, art, &paragraphs_json, &incisos_json).await? {
        report.articles_added += 1;
        if !norm_is_new {
            record_article_added_revision(tx, norm_id, art).await?;
        }
        return Ok(());
    }
    let existing = lock_existing_article(tx, norm_id, &art.article_key)
        .await?
        .ok_or_else(|| laravel::Error::msg("artigo ausente após conflito de inserção"))?;
    apply_article_update(tx, existing.id, art, &paragraphs_json, &incisos_json).await?;
    record_article_change(tx, norm_id, &existing, art, report).await
}

async fn record_article_added_revision(
    tx: &mut db::Transaction<'_>,
    norm_id: i64,
    art: &ValidatedArticle,
) -> laravel::Result<()> {
    insert_revision(
        tx,
        &RevisionEntry {
            norm_id,
            article_key: Some(&art.article_key),
            change_kind: "article_added",
            previous_sha256: None,
            new_sha256: &art.content_sha256,
            redacao_dada_por: art.redacao_dada_por.as_deref(),
            revoked_by: art.revoked_by.as_deref(),
            source_url: &art.source_url,
        },
    )
    .await
}

async fn record_article_change(
    tx: &mut db::Transaction<'_>,
    norm_id: i64,
    existing: &ExistingArticle,
    art: &ValidatedArticle,
    report: &mut SyncReport,
) -> laravel::Result<()> {
    let Some(change_kind) = classify_article_change(existing, art) else {
        report.articles_unchanged += 1;
        return Ok(());
    };
    insert_revision(
        tx,
        &RevisionEntry {
            norm_id,
            article_key: Some(&art.article_key),
            change_kind,
            previous_sha256: Some(&existing.content_sha256),
            new_sha256: &art.content_sha256,
            redacao_dada_por: art.redacao_dada_por.as_deref(),
            revoked_by: art.revoked_by.as_deref(),
            source_url: &art.source_url,
        },
    )
    .await?;
    if change_kind == "article_revoked" {
        report.articles_revoked += 1;
    } else {
        report.articles_amended += 1;
    }
    Ok(())
}

fn classify_article_change(existing: &ExistingArticle, art: &ValidatedArticle) -> Option<&'static str> {
    let newly_revoked = (!existing.revoked && art.revoked) || (art.revoked && existing.revoked_by != art.revoked_by);
    if newly_revoked {
        return Some("article_revoked");
    }
    let amended = existing.content_sha256 != art.content_sha256
        || existing.redacao_dada_por != art.redacao_dada_por
        || existing.revoked != art.revoked;
    amended.then_some("article_amended")
}

async fn try_insert_article(
    tx: &mut db::Transaction<'_>,
    norm_id: i64,
    art: &ValidatedArticle,
    paragraphs_json: &Value,
    incisos_json: &Value,
) -> laravel::Result<bool> {
    let row = tx
        .query(
            "INSERT INTO federal_norm_articles (
                federal_norm_id, article_key, article_label, caput, paragraphs_json, incisos_json,
                full_text, revoked, revoked_by, redacao_dada_por, source_url, content_sha256, fetched_at
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             ON CONFLICT (federal_norm_id, article_key) DO NOTHING
             RETURNING id",
        )
        .bind(norm_id)
        .bind(&art.article_key)
        .bind(&art.article_label)
        .bind(&art.caput)
        .bind(paragraphs_json)
        .bind(incisos_json)
        .bind(&art.full_text)
        .bind(art.revoked)
        .bind(&art.revoked_by)
        .bind(&art.redacao_dada_por)
        .bind(&art.source_url)
        .bind(&art.content_sha256)
        .bind(art.fetched_at)
        .select_one_as::<IdRow>()
        .await?;
    Ok(row.is_some())
}

async fn lock_existing_article(
    tx: &mut db::Transaction<'_>,
    norm_id: i64,
    article_key: &str,
) -> laravel::Result<Option<ExistingArticle>> {
    tx.query(
        "SELECT id, content_sha256, revoked, revoked_by, redacao_dada_por
         FROM federal_norm_articles
         WHERE federal_norm_id = $1 AND article_key = $2
         FOR UPDATE",
    )
    .bind(norm_id)
    .bind(article_key)
    .select_one_as::<ExistingArticle>()
    .await
}

async fn apply_article_update(
    tx: &mut db::Transaction<'_>,
    id: i64,
    art: &ValidatedArticle,
    paragraphs_json: &Value,
    incisos_json: &Value,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE federal_norm_articles
         SET article_label = $1, caput = $2, paragraphs_json = $3, incisos_json = $4,
             full_text = $5, revoked = $6, revoked_by = $7, redacao_dada_por = $8,
             source_url = $9, content_sha256 = $10, fetched_at = $11, updated_at = NOW()
         WHERE id = $12",
    )
    .bind(&art.article_label)
    .bind(&art.caput)
    .bind(paragraphs_json)
    .bind(incisos_json)
    .bind(&art.full_text)
    .bind(art.revoked)
    .bind(&art.revoked_by)
    .bind(&art.redacao_dada_por)
    .bind(&art.source_url)
    .bind(&art.content_sha256)
    .bind(art.fetched_at)
    .bind(id)
    .statement()
    .await?;
    Ok(())
}

async fn insert_revision(tx: &mut db::Transaction<'_>, entry: &RevisionEntry<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO federal_norm_revisions (
            federal_norm_id, article_key, change_kind, previous_sha256, new_sha256,
            redacao_dada_por, revoked_by, source_url, detected_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())",
    )
    .bind(entry.norm_id)
    .bind(entry.article_key)
    .bind(entry.change_kind)
    .bind(entry.previous_sha256)
    .bind(entry.new_sha256)
    .bind(entry.redacao_dada_por)
    .bind(entry.revoked_by)
    .bind(entry.source_url)
    .statement()
    .await?;
    Ok(())
}
