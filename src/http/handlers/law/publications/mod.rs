//! Publications inbox (Jurídico > Publicações, #27). Behaviour spec: `docs/domain/publications.md`.

pub mod deadlines;
pub mod dismissals;
pub mod links;

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::http::handlers::deadlines::{MemberOption, firm_members};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication::{
    PENDING_STATUSES, STATUS_DISMISSED, STATUS_MATCHED, STATUS_PROCESSED, STATUS_UNMATCHED,
};
use crate::models::sealed_case_view::SURFACE_PUBLICATION;
use crate::models::{
    Deadline, DeadlinePolicy, LegalCase, Publication, PublicationDeadline, PublicationPolicy, PublicationRevision,
    SealedCaseView, User,
};
use crate::services::publications::html_to_text;
use crate::support::deadlines::CourtRef;
use crate::support::oab::{normalize_number, normalize_section};

const PER_PAGE: u64 = 25;
/// Inbox filters, in tab order. See `docs/domain/publications.md`, "Inbox filters".
pub const FILTERS: &[&str] = &[
    "pending",
    "new",
    "matched",
    "unmatched",
    "dismissed",
    "processed",
    "all",
];

#[laravel::query]
#[derive(Serialize)]
pub struct PublicationFilters {
    #[default = "pending".to_string()]
    #[validate(one_of("pending", "new", "matched", "unmatched", "dismissed", "processed", "all"))]
    pub status: String,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
}

#[derive(Serialize)]
struct PublicationRow {
    id: i64,
    tribunal: String,
    court_unit: Option<String>,
    case_number: Option<String>,
    communication_type: Option<String>,
    availability_date: civil::Date,
    publication_date: Option<civil::Date>,
    status: String,
    match_reason: Option<String>,
    legal_case_id: Option<i64>,
    case_title: Option<String>,
    suggested_user_name: Option<String>,
    cancelled: bool,
    is_new: bool,
}

#[derive(Serialize)]
struct FilterCount {
    key: &'static str,
    count: u64,
}

#[derive(Serialize)]
struct PublicationView {
    id: i64,
    source: String,
    source_id: String,
    source_url: Option<String>,
    tribunal: String,
    court_unit: Option<String>,
    case_number: Option<String>,
    court_ref: Option<String>,
    communication_type: Option<String>,
    document_type: Option<String>,
    procedural_class: Option<String>,
    medium: Option<String>,
    availability_date: civil::Date,
    publication_date: Option<civil::Date>,
    publication_rule_version: Option<String>,
    status: String,
    match_reason: Option<String>,
    dismissed_reason: Option<String>,
    cancelled: bool,
    cancelled_on: Option<civil::Date>,
    cancellation_reason: Option<String>,
    first_seen_at: Timestamp,
    last_seen_at: Timestamp,
    revisions: u64,
    text: String,
    lawyers: Vec<LawyerView>,
}

#[derive(Serialize)]
struct LawyerView {
    name: String,
    oab: Option<String>,
}

#[derive(Serialize)]
pub struct CaseSummary {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
}

#[derive(Serialize)]
struct LinkedDeadline {
    id: i64,
    title: String,
    fatal_deadline: civil::Date,
    completed: bool,
    cancelled: bool,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<PublicationFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationPolicy::view_any, ctx.firm.id).await?;

    let cases = visible_cases(user.id, ctx.firm.id).await?;

    let counts = filter_counts(user.id, ctx.firm.id).await?;
    let page = Publication::query()
        .filter(scope(user.id, ctx.firm.id, &filters.status))
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .paginate(PER_PAGE)
        .await?
        .with_query_string();

    // Tribunal freshness (#90): tribunals of the user's active cases without a DJEN batch for N business days.
    let stale_tribunals = crate::services::publications::freshness::stale_tribunals_today(user.id, ctx.firm.id).await?;
    // Caderno reconciliation audit link (#89).
    let can_audit = crate::models::CadernoRunPolicy::view_any(&user, ctx.firm.id).await;
    let case_titles: HashMap<i64, String> = cases.iter().map(|c| (c.id, case_summary(c).title)).collect();
    let names = user_names(page.items().iter().filter_map(|p| p.suggested_user_id)).await?;
    let publications = page.map(|p| publication_row(p, &case_titles, &names));

    Ok(inertia::render(
        "Erp/Law/Publications/Index",
        props! {
            firm => ctx.firm,
            publications => publications,
            filters => filters,
            counts => counts,
            stale_tribunals => stale_tribunals,
            can_audit => can_audit,
        },
    )
    .without_ssr())
}

async fn filter_counts(user_id: i64, firm_id: i64) -> laravel::Result<Vec<FilterCount>> {
    let mut counts = Vec::with_capacity(FILTERS.len());
    for key in FILTERS {
        let count = Publication::query()
            .filter(scope(user_id, firm_id, key))
            .count()
            .await?;
        counts.push(FilterCount { key, count });
    }
    Ok(counts)
}

fn publication_row(p: Publication, case_titles: &HashMap<i64, String>, names: &HashMap<i64, String>) -> PublicationRow {
    PublicationRow {
        case_number: p.real_case_number(),
        case_title: p.legal_case_id.and_then(|id| case_titles.get(&id).cloned()),
        suggested_user_name: p.suggested_user_id.and_then(|id| names.get(&id).cloned()),
        cancelled: p.is_cancelled(),
        is_new: p.is_new(),
        id: p.id,
        tribunal: p.tribunal,
        court_unit: p.court_unit,
        communication_type: p.communication_type,
        availability_date: p.availability_date,
        publication_date: p.publication_date,
        status: p.status,
        match_reason: p.match_reason,
        legal_case_id: p.legal_case_id,
    }
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::view, &publication).await?;

    mark_seen(&mut publication).await?;

    let cases = visible_cases(user.id, ctx.firm.id).await?;
    let linked_case = record_linked_case(user.id, &publication, &cases).await?;
    let case_options: Vec<CaseSummary> = cases.iter().map(case_summary).collect();

    let suggested_user = suggested_user(&publication).await?;
    let deadlines = linked_deadlines(&publication).await?;
    let revisions = revision_count(&publication).await?;

    let can_manage = PublicationPolicy::manage(&user, &publication).await;
    let can_create_deadline = can_manage && DeadlinePolicy::create(&user, ctx.firm.id).await;
    let members = match can_create_deadline {
        true => firm_members(ctx.firm.id).await?,
        false => Vec::new(),
    };
    let court_units = deadlines::court_choices(&publication, &cases, can_create_deadline).await?;

    Ok(inertia::render(
        "Erp/Law/Publications/Show",
        props! {
            firm => ctx.firm,
            publication => view(publication, revisions),
            linked_case => linked_case,
            cases => if can_manage { case_options } else { Vec::new() },
            suggested_user => suggested_user,
            deadlines => deadlines,
            members => members,
            can_manage => can_manage,
            can_create_deadline => can_create_deadline,
            court_units => court_units,
        },
    )
    .without_ssr())
}

async fn record_linked_case(
    user_id: i64,
    publication: &Publication,
    cases: &[LegalCase],
) -> laravel::Result<Option<CaseSummary>> {
    let linked = publication
        .legal_case_id
        .and_then(|id| cases.iter().find(|c| c.id == id));
    if let Some(case) = linked {
        // Opening a sealed case's publication is a view of the case (#99).
        SealedCaseView::record(user_id, case, SURFACE_PUBLICATION).await?;
    }
    Ok(linked.map(case_summary))
}

async fn mark_seen(publication: &mut Publication) -> laravel::Result<()> {
    if publication.seen_at.is_none() {
        update!(publication {
            seen_at: Some(laravel::now().timestamp()),
        })
        .await?;
    }
    Ok(())
}

async fn suggested_user(publication: &Publication) -> laravel::Result<Option<MemberOption>> {
    let Some(id) = publication.suggested_user_id else {
        return Ok(None);
    };
    Ok(User::find(id).await?.map(|u| MemberOption { id: u.id, name: u.name }))
}

async fn revision_count(publication: &Publication) -> laravel::Result<u64> {
    PublicationRevision::query()
        .filter(
            PublicationRevision::firm_id.eq(publication.firm_id)
                & PublicationRevision::publication_id.eq(publication.id),
        )
        .count()
        .await
}

/// The cases this user may see in the publications module (sealed-case allow-list, #28): listing, showing and
/// linking all go through here.
pub async fn visible_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id))
        .order_by(LegalCase::title.asc())
        .order_by(LegalCase::id.asc())
        .get()
        .await
}

/// One of the user's visible cases, or `None` (never revealing whether another firm's case exists).
pub async fn find_visible_case(user_id: i64, firm_id: i64, case_id: i64) -> laravel::Result<Option<LegalCase>> {
    Ok(visible_cases(user_id, firm_id)
        .await?
        .into_iter()
        .find(|c| c.id == case_id))
}

/// The firm's publication, or 404. A publication linked to a case the user cannot see is a 404 too.
pub async fn find_visible_publication(user: &User, firm_id: i64, id: i64) -> laravel::Result<Publication> {
    let publication = Publication::query()
        .filter(Publication::id.eq(id) & Publication::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if let Some(case_id) = publication.legal_case_id
        && find_visible_case(user.id, firm_id, case_id).await?.is_none()
    {
        return Err(laravel::abort(404));
    }

    Ok(publication)
}

pub fn show_path(id: i64) -> String {
    format!("/erp/juridico/publicacoes/{id}")
}

/// Firm scope, cases visible to the user only, then the inbox filter (one of [`FILTERS`]). Início uses it too (#392).
pub fn scope(user_id: i64, firm_id: i64, filter: &str) -> laravel::db::Condition {
    let mut condition = Publication::firm_id.eq(firm_id)
        & (Publication::legal_case_id.is_null()
            | Publication::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)));

    match filter {
        "pending" => condition &= Publication::status.is_in(PENDING_STATUSES.iter().copied()),
        "new" => {
            condition &= Publication::status.is_in(PENDING_STATUSES.iter().copied()) & Publication::seen_at.is_null()
        }
        "matched" => condition &= Publication::status.eq(STATUS_MATCHED),
        "unmatched" => condition &= Publication::status.eq(STATUS_UNMATCHED),
        "dismissed" => condition &= Publication::status.eq(STATUS_DISMISSED),
        "processed" => condition &= Publication::status.eq(STATUS_PROCESSED),
        _ => {}
    }

    condition
}

/// The only place this module reads a case's title and number, through `LegalCase::text()` (sealed cases, #28).
fn case_summary(legal_case: &LegalCase) -> CaseSummary {
    let text = legal_case.text();
    CaseSummary {
        id: legal_case.id,
        title: text.title,
        case_number: text.case_number,
    }
}

/// Shown instead of a publication's text once the retention job scrubbed it (#105).
const PURGED_TEXT: &str =
    "Texto eliminado: prazo de retenção de 5 anos após o arquivamento definitivo do processo (LGPD).";

fn visible_text(publication: &Publication, raw_text: &str) -> String {
    match publication.content_purged_at {
        Some(_) => PURGED_TEXT.to_string(),
        None => html_to_text(raw_text),
    }
}

fn lawyers_of(payload: &serde_json::Value) -> Vec<LawyerView> {
    let entries = payload["destinatarioadvogados"].as_array().into_iter().flatten();
    entries
        .map(|entry| {
            let lawyer = &entry["advogado"];
            let number = lawyer["numero_oab"].as_str().and_then(normalize_number);
            let state = lawyer["uf_oab"].as_str().and_then(normalize_section);
            LawyerView {
                name: lawyer["nome"].as_str().unwrap_or_default().to_string(),
                oab: number.zip(state).map(|(n, s)| format!("OAB/{s} {n}")),
            }
        })
        .collect()
}

fn view(publication: Publication, revisions: u64) -> PublicationView {
    let content = publication.content();
    let lawyers = lawyers_of(&content.raw_payload);

    PublicationView {
        court_ref: content
            .case_number
            .as_deref()
            .and_then(CourtRef::parse)
            .and_then(|c| c.code()),
        cancelled: publication.is_cancelled(),
        // Scrubbed by the retention job (#105, ADR 0019): say why the text is gone.
        text: visible_text(&publication, &content.raw_text),
        lawyers,
        revisions,
        id: publication.id,
        source: publication.source,
        source_id: publication.source_id,
        source_url: content.source_url,
        tribunal: publication.tribunal,
        court_unit: publication.court_unit,
        case_number: content.case_number,
        communication_type: publication.communication_type,
        document_type: publication.document_type,
        procedural_class: publication.procedural_class,
        medium: publication.medium,
        availability_date: publication.availability_date,
        publication_date: publication.publication_date,
        publication_rule_version: publication.publication_rule_version,
        status: publication.status,
        match_reason: publication.match_reason,
        dismissed_reason: publication.dismissed_reason,
        cancelled_on: publication.cancelled_on,
        cancellation_reason: publication.cancellation_reason,
        first_seen_at: publication.first_seen_at,
        last_seen_at: publication.last_seen_at,
    }
}

async fn linked_deadlines(publication: &Publication) -> laravel::Result<Vec<LinkedDeadline>> {
    let deadline_ids: Vec<i64> = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .get()
        .await?
        .into_iter()
        .map(|link| link.deadline_id)
        .collect();
    if deadline_ids.is_empty() {
        return Ok(Vec::new());
    }

    Ok(Deadline::query()
        .filter(Deadline::firm_id.eq(publication.firm_id) & Deadline::id.is_in(&deadline_ids))
        .order_by(Deadline::fatal_deadline.asc())
        .get()
        .await?
        .into_iter()
        .map(|d| LinkedDeadline {
            id: d.id,
            title: d.title,
            fatal_deadline: d.fatal_deadline,
            completed: d.completed_at.is_some(),
            cancelled: d.cancelled_at.is_some(),
        })
        .collect())
}

async fn user_names(ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let mut names = HashMap::new();
    for id in ids {
        if names.contains_key(&id) {
            continue;
        }
        if let Some(user) = User::find(id).await? {
            names.insert(id, user.name);
        }
    }
    Ok(names)
}
