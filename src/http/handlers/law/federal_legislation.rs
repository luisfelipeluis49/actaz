//! Read-only staff views for the global versioned federal legislation corpus (#216, ADR 0081).

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::services::FederalLegislation;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    FederalNorm, FederalNormArticle, FederalNormPolicy, FederalNormRevision, NORM_TYPES, NORM_VALIDITY_STATUSES, User,
    norm_change_kind_label_pt, norm_type_label_pt, norm_validity_label_pt, norm_validity_warning_pt,
};
use crate::services::federal_legislation::lookup::format_timestamp_br;
use crate::services::federal_legislation::{MAX_QUERY_CHARS, NormSearchFilters, NormSearchHit, browse_norms};

#[laravel::query]
pub struct LegislationQuery {
    pub q: Option<String>,
    pub norm_type: Option<String>,
    pub validity_status: Option<String>,
}

#[derive(Serialize)]
struct NormListItem {
    id: i64,
    urn: String,
    norm_type: String,
    norm_type_label: String,
    code: String,
    number: String,
    year: i32,
    title: String,
    ementa: String,
    source_url: String,
    content_sha256: String,
    validity_status: String,
    validity_status_label: String,
    validity_checked_at: Option<String>,
    fetched_at: String,
    fetched_on_br: String,
    validity_warning: Option<String>,
    href: String,
}

#[derive(Serialize)]
struct NormDetail {
    id: i64,
    urn: String,
    norm_type: String,
    norm_type_label: String,
    code: String,
    number: String,
    year: i32,
    title: String,
    ementa: String,
    source_url: String,
    content_sha256: String,
    validity_status: String,
    validity_status_label: String,
    validity_checked_at: Option<String>,
    fetched_at: String,
    fetched_on_br: String,
    validity_warning: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize)]
struct NormArticleItem {
    id: i64,
    anchor_id: String,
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
    content_sha256: String,
    fetched_at: String,
    fetched_on_br: String,
}

#[derive(Serialize)]
struct NormRevisionItem {
    id: i64,
    article_key: Option<String>,
    change_kind: String,
    change_kind_label: String,
    previous_sha256: Option<String>,
    new_sha256: String,
    redacao_dada_por: Option<String>,
    revoked_by: Option<String>,
    source_url: String,
    detected_at: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(raw): Query<LegislationQuery>,
    config: Section<FederalLegislation>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FederalNormPolicy::view_any, ctx.firm.id).await?;

    let (q, filters) = parse_index_filters(&raw);
    let hits = browse_norms(Some(&q), &filters)
        .await
        .map_err(|err| laravel::Error::msg(err.to_string()))?;
    let norms: Vec<NormListItem> = hits.into_iter().map(hit_to_list_item).collect();
    let total = norms.len();

    Ok(inertia::render(
        "Erp/Law/Legislation/Index",
        props! {
            firm_name => ctx.firm.name,
            filters => json!({
                "q": q,
                "norm_type": filters.norm_type,
                "validity_status": filters.validity_status,
            }),
            norm_types => norm_type_options(),
            validity_statuses => validity_status_options(),
            norms => norms,
            total => total,
            sync_enabled => config.sync_enabled,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FederalNormPolicy::view_any, ctx.firm.id).await?;

    let norm = FederalNorm::find(id).await?.ok_or_else(|| laravel::abort(404))?;
    let mut articles = FederalNormArticle::query()
        .filter(FederalNormArticle::federal_norm_id.eq(norm.id))
        .get()
        .await?;
    articles.sort_by_key(|a| article_sort_key(&a.article_key));

    let revisions = FederalNormRevision::query()
        .filter(FederalNormRevision::federal_norm_id.eq(norm.id))
        .order_by(FederalNormRevision::detected_at.desc())
        .order_by(FederalNormRevision::id.desc())
        .limit(100)
        .get()
        .await?;

    let detail = norm_to_detail(norm);
    let article_items: Vec<NormArticleItem> = articles.into_iter().map(article_to_item).collect();
    let revision_items: Vec<NormRevisionItem> = revisions.into_iter().map(revision_to_item).collect();

    Ok(inertia::render(
        "Erp/Law/Legislation/Show",
        props! {
            firm_name => ctx.firm.name,
            norm => detail,
            articles => article_items,
            revisions => revision_items,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn parse_index_filters(raw: &LegislationQuery) -> (String, NormSearchFilters) {
    let q: String = raw
        .q
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(MAX_QUERY_CHARS)
        .collect();
    let filters = NormSearchFilters {
        norm_type: normalize_filter(raw.norm_type.as_deref(), &NORM_TYPES),
        validity_status: normalize_filter(raw.validity_status.as_deref(), &NORM_VALIDITY_STATUSES),
        limit: 100,
    };
    (q, filters)
}

fn normalize_filter(raw: Option<&str>, allowed: &[&str]) -> Option<String> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let lower = trimmed.to_ascii_lowercase();
    allowed.contains(&lower.as_str()).then_some(lower)
}

fn article_sort_key(key: &str) -> (u64, String) {
    let digits: String = key.chars().take_while(|c| c.is_ascii_digit()).collect();
    let num = digits.parse::<u64>().unwrap_or(u64::MAX);
    (num, key.to_string())
}

fn norm_type_options() -> Vec<Value> {
    NORM_TYPES
        .into_iter()
        .map(|t| json!({ "value": t, "label": norm_type_label_pt(t) }))
        .collect()
}

fn validity_status_options() -> Vec<Value> {
    NORM_VALIDITY_STATUSES
        .into_iter()
        .map(|s| json!({ "value": s, "label": norm_validity_label_pt(s) }))
        .collect()
}

fn hit_to_list_item(hit: NormSearchHit) -> NormListItem {
    let href = format!("/erp/juridico/legislacao/{}", hit.id);
    NormListItem {
        id: hit.id,
        urn: hit.urn,
        norm_type: hit.norm_type,
        norm_type_label: hit.norm_type_label,
        code: hit.code,
        number: hit.number,
        year: hit.year,
        title: hit.title,
        ementa: hit.ementa,
        source_url: hit.source_url,
        content_sha256: hit.content_sha256,
        validity_status: hit.validity_status,
        validity_status_label: hit.validity_status_label,
        validity_checked_at: hit.validity_checked_at,
        fetched_at: hit.fetched_at,
        fetched_on_br: hit.fetched_on_br,
        validity_warning: hit.validity_warning,
        href,
    }
}

fn norm_to_detail(row: FederalNorm) -> NormDetail {
    let norm_type_label = norm_type_label_pt(&row.norm_type).to_string();
    let validity_status_label = norm_validity_label_pt(&row.validity_status).to_string();
    let validity_warning = norm_validity_warning_pt(&row.validity_status).map(str::to_string);
    let fetched_on_br = format_timestamp_br(row.fetched_at);
    NormDetail {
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
        created_at: row.created_at.to_string(),
        updated_at: row.updated_at.to_string(),
    }
}

fn article_to_item(art: FederalNormArticle) -> NormArticleItem {
    let anchor_id = format!("art-{}", art.article_key);
    let fetched_on_br = format_timestamp_br(art.fetched_at);
    NormArticleItem {
        id: art.id,
        anchor_id,
        article_key: art.article_key,
        article_label: art.article_label,
        caput: art.caput,
        paragraphs_json: art.paragraphs_json,
        incisos_json: art.incisos_json,
        full_text: art.full_text,
        revoked: art.revoked,
        revoked_by: art.revoked_by,
        redacao_dada_por: art.redacao_dada_por,
        source_url: art.source_url,
        content_sha256: art.content_sha256,
        fetched_at: art.fetched_at.to_string(),
        fetched_on_br,
    }
}

fn revision_to_item(rev: FederalNormRevision) -> NormRevisionItem {
    let change_kind_label = norm_change_kind_label_pt(&rev.change_kind).to_string();
    NormRevisionItem {
        id: rev.id,
        article_key: rev.article_key,
        change_kind: rev.change_kind,
        change_kind_label,
        previous_sha256: rev.previous_sha256,
        new_sha256: rev.new_sha256,
        redacao_dada_por: rev.redacao_dada_por,
        revoked_by: rev.revoked_by,
        source_url: rev.source_url,
        detected_at: rev.detected_at.to_string(),
    }
}
