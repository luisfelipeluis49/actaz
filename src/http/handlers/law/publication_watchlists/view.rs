//! View models and queries for the publication watchlist Inertia page (#217).

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::models::publication_watchlist::{KIND_CUSTOM_TERM, STATUS_DISMISSED, STATUS_LINKED, STATUS_PENDING_REVIEW};
use crate::models::{Contact, LegalCase, PublicationWatchlist, PublicationWatchlistHit, User};

const HIT_FILTERS: &[&str] = &[STATUS_PENDING_REVIEW, STATUS_LINKED, STATUS_DISMISSED, "all"];

pub(super) struct WatchlistPageData {
    pub watchlists: Vec<WatchlistRow>,
    pub contacts: Vec<ContactOption>,
    pub hits: Vec<WatchlistHitRow>,
    pub cases: Vec<CaseOption>,
    pub counts: Vec<StatusCount>,
}

#[derive(Serialize)]
pub(super) struct WatchlistRow {
    id: i64,
    kind: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    term: String,
    purpose_note: Option<String>,
    active: bool,
    pending_hits_count: i64,
    created_at: Timestamp,
}

#[derive(Serialize)]
pub(super) struct WatchlistHitRow {
    id: i64,
    watchlist_id: i64,
    watchlist_kind: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    legal_case_id: Option<i64>,
    case_title: Option<String>,
    source: String,
    source_id: String,
    tribunal: Option<String>,
    case_number: Option<String>,
    availability_date: civil::Date,
    matched_term: String,
    excerpt: String,
    source_url: Option<String>,
    status: String,
    homonym_warning: bool,
    homonym_confirmed: bool,
    reviewed_by_name: Option<String>,
    reviewed_at: Option<Timestamp>,
    expires_at: Timestamp,
    revision: i64,
}

#[derive(Serialize)]
pub(super) struct ContactOption {
    id: i64,
    name: String,
    contact_type: String,
}

#[derive(Serialize)]
pub(super) struct CaseOption {
    id: i64,
    title: String,
    case_number: Option<String>,
}

#[derive(Serialize)]
pub(super) struct StatusCount {
    key: &'static str,
    count: u64,
}

pub(super) async fn load_page_data(
    user_id: i64,
    firm_id: i64,
    status: &str,
    can_manage: bool,
) -> laravel::Result<WatchlistPageData> {
    let watchlists_raw = load_watchlists(firm_id).await?;
    let contacts_raw = load_firm_contacts(firm_id).await?;
    let cases_raw = load_visible_cases(user_id, firm_id).await?;
    let visible_case_ids: HashSet<i64> = cases_raw.iter().map(|c| c.id).collect();
    let hits_raw = load_hits(firm_id, user_id, status).await?;
    let counts = hit_counts(firm_id, user_id).await?;
    let pending_by_wl = pending_counts_by_watchlist(firm_id, &visible_case_ids).await?;

    let contact_names: HashMap<i64, String> = contacts_raw.iter().map(|c| (c.id, c.name.clone())).collect();
    let wl_kinds: HashMap<i64, String> = watchlists_raw.iter().map(|w| (w.id, w.kind.clone())).collect();
    let case_titles: HashMap<i64, String> = cases_raw.iter().map(|c| (c.id, c.title.clone())).collect();
    let reviewer_names = load_user_names(hits_raw.iter().filter_map(|h| h.reviewed_by_user_id)).await?;

    let watchlists = watchlists_raw
        .into_iter()
        .map(|w| build_watchlist_row(w, &contact_names, &pending_by_wl))
        .collect();
    let hits = hits_raw
        .into_iter()
        .map(|h| build_hit_row(h, &wl_kinds, &contact_names, &case_titles, &reviewer_names))
        .collect();
    let contacts = build_contact_options(contacts_raw, can_manage);
    let cases = if can_manage { cases_raw } else { Vec::new() };

    Ok(WatchlistPageData {
        watchlists,
        contacts,
        hits,
        cases,
        counts,
    })
}

fn build_contact_options(contacts: Vec<Contact>, can_manage: bool) -> Vec<ContactOption> {
    if !can_manage {
        return Vec::new();
    }
    contacts
        .into_iter()
        .map(|c| ContactOption {
            id: c.id,
            name: c.name,
            contact_type: c.contact_type,
        })
        .collect()
}

async fn load_watchlists(firm_id: i64) -> laravel::Result<Vec<PublicationWatchlist>> {
    PublicationWatchlist::query()
        .filter(PublicationWatchlist::firm_id.eq(firm_id))
        .order_by(PublicationWatchlist::id.desc())
        .get()
        .await
}

async fn load_firm_contacts(firm_id: i64) -> laravel::Result<Vec<Contact>> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::anonymized_at.is_null())
        .order_by(Contact::name.asc())
        .get()
        .await
}

async fn load_visible_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id))
        .order_by(LegalCase::id.desc())
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .map(|c| {
            let text = c.text();
            CaseOption {
                id: c.id,
                title: text.title,
                case_number: text.case_number,
            }
        })
        .collect())
}

fn visible_hits_condition(firm_id: i64, user_id: i64) -> db::Condition {
    PublicationWatchlistHit::firm_id.eq(firm_id)
        & (PublicationWatchlistHit::legal_case_id.is_null()
            | PublicationWatchlistHit::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)))
}

async fn load_hits(firm_id: i64, user_id: i64, status: &str) -> laravel::Result<Vec<PublicationWatchlistHit>> {
    let base = visible_hits_condition(firm_id, user_id);
    let filter = if status == "all" {
        base
    } else {
        base & PublicationWatchlistHit::status.eq(status)
    };
    PublicationWatchlistHit::query()
        .filter(filter)
        .order_by(PublicationWatchlistHit::availability_date.desc())
        .order_by(PublicationWatchlistHit::id.desc())
        .get()
        .await
}

async fn hit_counts(firm_id: i64, user_id: i64) -> laravel::Result<Vec<StatusCount>> {
    let mut counts = Vec::with_capacity(HIT_FILTERS.len());
    for &key in HIT_FILTERS {
        let base = visible_hits_condition(firm_id, user_id);
        let filter = if key == "all" {
            base
        } else {
            base & PublicationWatchlistHit::status.eq(key)
        };
        let count = PublicationWatchlistHit::query().filter(filter).count().await?;
        counts.push(StatusCount { key, count });
    }
    Ok(counts)
}

async fn pending_counts_by_watchlist(
    firm_id: i64,
    visible_case_ids: &HashSet<i64>,
) -> laravel::Result<HashMap<i64, i64>> {
    let rows = db::query!(
        "SELECT watchlist_id, legal_case_id
         FROM publication_watchlist_hits
         WHERE firm_id = {firm_id} AND status = 'pending_review'"
    )
    .select_as::<(i64, Option<i64>)>()
    .await?;
    let mut counts = HashMap::new();
    for (wl_id, case_id) in rows {
        if case_id.is_none_or(|id| visible_case_ids.contains(&id)) {
            *counts.entry(wl_id).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

async fn load_user_names(ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let unique: Vec<i64> = ids.collect();
    if unique.is_empty() {
        return Ok(HashMap::new());
    }
    let users = User::query().filter(User::id.is_in(unique)).get().await?;
    Ok(users.into_iter().map(|u| (u.id, u.name)).collect())
}

fn build_watchlist_row(
    w: PublicationWatchlist,
    contact_names: &HashMap<i64, String>,
    pending_by_wl: &HashMap<i64, i64>,
) -> WatchlistRow {
    WatchlistRow {
        contact_name: w.contact_id.and_then(|id| contact_names.get(&id).cloned()),
        pending_hits_count: pending_by_wl.get(&w.id).copied().unwrap_or(0),
        id: w.id,
        kind: w.kind,
        contact_id: w.contact_id,
        term: w.term,
        purpose_note: w.purpose_note,
        active: w.active,
        created_at: w.created_at,
    }
}

fn build_hit_row(
    h: PublicationWatchlistHit,
    wl_kinds: &HashMap<i64, String>,
    contact_names: &HashMap<i64, String>,
    case_titles: &HashMap<i64, String>,
    reviewer_names: &HashMap<i64, String>,
) -> WatchlistHitRow {
    WatchlistHitRow {
        watchlist_kind: wl_kinds
            .get(&h.watchlist_id)
            .cloned()
            .unwrap_or_else(|| KIND_CUSTOM_TERM.to_string()),
        contact_name: h.contact_id.and_then(|id| contact_names.get(&id).cloned()),
        case_title: h.legal_case_id.and_then(|id| case_titles.get(&id).cloned()),
        reviewed_by_name: h.reviewed_by_user_id.and_then(|id| reviewer_names.get(&id).cloned()),
        id: h.id,
        watchlist_id: h.watchlist_id,
        contact_id: h.contact_id,
        legal_case_id: h.legal_case_id,
        source: h.source,
        source_id: h.source_id,
        tribunal: h.tribunal,
        case_number: h.case_number,
        availability_date: h.availability_date,
        matched_term: h.matched_term,
        excerpt: h.excerpt,
        source_url: h.source_url,
        status: h.status,
        homonym_warning: h.homonym_warning,
        homonym_confirmed: h.homonym_confirmed,
        reviewed_at: h.reviewed_at,
        expires_at: h.expires_at,
        revision: h.revision,
    }
}
