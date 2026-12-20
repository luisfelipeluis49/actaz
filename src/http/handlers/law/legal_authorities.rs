//! Read-only staff views for the global official STF/STJ legal-authority corpus (#215, ADR 0080).

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::services::LegalAuthorities;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    COURTS, KINDS, LegalAuthority, LegalAuthorityPolicy, LegalAuthorityRevision, User, VALIDITY_STATUSES,
    change_kind_label_pt, kind_label_pt, validity_status_label_pt, validity_warning_pt,
};
use crate::services::legal_authorities::{
    AuthoritySearchFilters, AuthoritySearchHit, MAX_QUERY_CHARS, browse_authorities,
};

#[laravel::query]
pub struct AuthoritiesQuery {
    pub q: Option<String>,
    pub court: Option<String>,
    pub kind: Option<String>,
    pub validity_status: Option<String>,
}

#[derive(Serialize)]
struct AuthorityListItem {
    id: i64,
    court: String,
    kind: String,
    kind_label: String,
    identifier: String,
    title: String,
    enunciado: String,
    source_url: String,
    edition: String,
    published_on: String,
    validity_status: String,
    validity_status_label: String,
    validity_checked_at: Option<String>,
    retrieved_at: String,
    text_sha256: String,
    validity_warning: Option<String>,
    href: String,
}

#[derive(Serialize)]
struct AuthorityDetail {
    id: i64,
    court: String,
    kind: String,
    kind_label: String,
    identifier: String,
    title: String,
    enunciado: String,
    source_url: String,
    edition: String,
    published_on: String,
    validity_status: String,
    validity_status_label: String,
    validity_checked_at: Option<String>,
    retrieved_at: String,
    text_sha256: String,
    validity_warning: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize)]
struct AuthorityRevisionItem {
    id: i64,
    previous_enunciado: String,
    new_enunciado: String,
    previous_sha256: String,
    new_sha256: String,
    previous_status: String,
    previous_status_label: String,
    new_status: String,
    new_status_label: String,
    change_kind: String,
    change_kind_label: String,
    source_url: String,
    detected_at: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(raw): Query<AuthoritiesQuery>,
    config: Section<LegalAuthorities>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalAuthorityPolicy::view_any, ctx.firm.id).await?;

    let (q, filters) = parse_index_filters(&raw);
    let hits = browse_authorities(Some(&q), &filters).await?;
    let authorities: Vec<AuthorityListItem> = hits.into_iter().map(hit_to_list_item).collect();
    let total = authorities.len();

    Ok(inertia::render(
        "Erp/Law/LegalAuthorities/Index",
        props! {
            firm_name => ctx.firm.name,
            filters => json!({
                "q": q,
                "court": filters.court,
                "kind": filters.kind,
                "validity_status": filters.validity_status,
            }),
            courts => COURTS,
            kinds => kind_options(),
            validity_statuses => validity_status_options(),
            authorities => authorities,
            total => total,
            sync_enabled => config.sync_enabled,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn parse_index_filters(raw: &AuthoritiesQuery) -> (String, AuthoritySearchFilters) {
    let q: String = raw
        .q
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(MAX_QUERY_CHARS)
        .collect();
    let filters = AuthoritySearchFilters {
        court: normalize_filter(raw.court.as_deref(), &COURTS, true),
        kind: normalize_filter(raw.kind.as_deref(), &KINDS, false),
        validity_status: normalize_filter(raw.validity_status.as_deref(), &VALIDITY_STATUSES, false),
        limit: 100,
    };
    (q, filters)
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalAuthorityPolicy::view_any, ctx.firm.id).await?;

    let authority = LegalAuthority::find(id).await?.ok_or_else(|| laravel::abort(404))?;
    let revisions = LegalAuthorityRevision::query()
        .filter(LegalAuthorityRevision::legal_authority_id.eq(authority.id))
        .order_by(LegalAuthorityRevision::detected_at.desc())
        .order_by(LegalAuthorityRevision::id.desc())
        .limit(100)
        .get()
        .await?;

    let detail = authority_to_detail(authority);
    let revision_items: Vec<AuthorityRevisionItem> = revisions.into_iter().map(revision_to_item).collect();

    Ok(inertia::render(
        "Erp/Law/LegalAuthorities/Show",
        props! {
            firm_name => ctx.firm.name,
            authority => detail,
            revisions => revision_items,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn normalize_filter(raw: Option<&str>, allowed: &[&str], uppercase: bool) -> Option<String> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let candidate = if uppercase {
        trimmed.to_ascii_uppercase()
    } else {
        trimmed.to_ascii_lowercase()
    };
    allowed.contains(&candidate.as_str()).then_some(candidate)
}

fn kind_options() -> Vec<Value> {
    KINDS
        .into_iter()
        .map(|k| json!({ "value": k, "label": kind_label_pt(k) }))
        .collect()
}

fn validity_status_options() -> Vec<Value> {
    VALIDITY_STATUSES
        .into_iter()
        .map(|s| json!({ "value": s, "label": validity_status_label_pt(s) }))
        .collect()
}

fn hit_to_list_item(hit: AuthoritySearchHit) -> AuthorityListItem {
    let href = format!("/erp/juridico/autoridades/{}", hit.id);
    AuthorityListItem {
        id: hit.id,
        court: hit.court,
        kind: hit.kind,
        kind_label: hit.kind_label,
        identifier: hit.identifier,
        title: hit.title,
        enunciado: hit.enunciado,
        source_url: hit.source_url,
        edition: hit.edition,
        published_on: hit.published_on,
        validity_status: hit.validity_status,
        validity_status_label: hit.validity_status_label,
        validity_checked_at: hit.validity_checked_at,
        retrieved_at: hit.retrieved_at,
        text_sha256: hit.text_sha256,
        validity_warning: hit.validity_warning,
        href,
    }
}

fn authority_to_detail(row: LegalAuthority) -> AuthorityDetail {
    let kind_label = kind_label_pt(&row.kind).to_string();
    let validity_status_label = validity_status_label_pt(&row.validity_status).to_string();
    let validity_warning = validity_warning_pt(&row.validity_status).map(str::to_string);
    AuthorityDetail {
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
        created_at: row.created_at.to_string(),
        updated_at: row.updated_at.to_string(),
    }
}

fn revision_to_item(rev: LegalAuthorityRevision) -> AuthorityRevisionItem {
    let previous_status_label = validity_status_label_pt(&rev.previous_status).to_string();
    let new_status_label = validity_status_label_pt(&rev.new_status).to_string();
    let change_kind_label = change_kind_label_pt(&rev.change_kind).to_string();
    AuthorityRevisionItem {
        id: rev.id,
        previous_enunciado: rev.previous_enunciado,
        new_enunciado: rev.new_enunciado,
        previous_sha256: rev.previous_sha256,
        new_sha256: rev.new_sha256,
        previous_status: rev.previous_status,
        previous_status_label,
        new_status: rev.new_status,
        new_status_label,
        change_kind: rev.change_kind,
        change_kind_label,
        source_url: rev.source_url,
        detected_at: rev.detected_at.to_string(),
    }
}
