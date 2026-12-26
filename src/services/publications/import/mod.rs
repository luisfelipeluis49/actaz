//! Import pipeline: targeted queries per firm, matching, idempotent storage and audit rows (ADR 0013).
//!
//! LGPD (Art. 6º III, necessidade): only items that match one of the firm's CNJ numbers or (OAB number, state)
//! pairs are stored. Everything else is dropped in memory and only counted in the audit row.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::{PublicationSource, RawPublication, SourceQuery};
use crate::models::deadline::court_calendar;
use crate::models::publication::{MATCH_CNJ_NUMBER, MATCH_OAB, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::{
    Firm, LegalCase, MemberOabRegistration, Publication, PublicationImportRun, PublicationRevision,
    publication::{PublicationContent, SealedPayload},
    record_activity,
};
use crate::services::case_act_explanations::withdraw_moved_publication;
use crate::services::publication_reviews::flag_derived_deadlines;
use crate::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, NationalCalendar, TriggerKind, is_excluded,
};
use crate::support::lenient_encrypted::Unreadable;
use crate::support::tribunals::publishing_court;

/// Business days re-queried on every run, to pick up late items and cancellations (spike 0007 §1.2:
/// cancellations "Pode levar algumas horas para refletir em todas as pesquisas").
pub const RECHECK_BUSINESS_DAYS: u32 = 3;

pub const SUBJECT_TYPE: &str = "Publication";

/// Calendar days covered by the weekly CNJ-number catch-up: a full week plus a margin for one failed run.
pub const CASE_CATCH_UP_DAYS: i32 = 8;

/// Case statuses whose CNJ numbers are queried directly.
pub(super) const QUERIED_CASE_STATUSES: &[&str] = &["active", "suspended"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportPlan {
    /// Start of the OAB queries' range (the re-check window).
    pub from: Date,
    pub to: Date,
    /// Start of the CNJ-number queries' range, when they run. They are a weekly catch-up (spike 0007, pipeline
    /// step 2), so they cover the whole week since the previous run, not only the re-check window.
    pub case_from: Option<Date>,
}

impl ImportPlan {
    /// The daily plan: OAB queries from [`RECHECK_BUSINESS_DAYS`] business days before `today`; on catch-up days,
    /// CNJ-number queries from [`CASE_CATCH_UP_DAYS`] calendar days before `today`.
    pub fn daily(today: Date, include_case_queries: bool) -> Self {
        let from = recheck_start(today, RECHECK_BUSINESS_DAYS);
        let case_from = include_case_queries.then(|| {
            today
                .checked_sub(i64::from(CASE_CATCH_UP_DAYS).days())
                .unwrap_or(from)
                .min(from)
        });

        Self {
            from,
            to: today,
            case_from,
        }
    }
}

/// Walks back `business_days` business days (national calendar; weekends and national holidays skipped). This is
/// a fetch window, not a deadline, so no court calendar is needed.
pub fn recheck_start(today: Date, business_days: u32) -> Date {
    let calendar = NationalCalendar;
    let court = CourtRef::unknown();
    let mut date = today;
    let mut remaining = business_days;

    while remaining > 0 {
        let Ok(previous) = date.checked_sub(1.day()) else {
            break;
        };
        date = previous;
        if !is_excluded(&calendar, &court, date) {
            remaining -= 1;
        }
    }

    date
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub queries: u32,
    pub failed_queries: u32,
    pub items_seen: u32,
    pub items_kept: u32,
    pub items_new: u32,
    pub items_changed: u32,
    pub items_cancelled: u32,
}

impl ImportSummary {
    fn add(&mut self, other: &QueryCounts) {
        self.items_seen += other.seen;
        self.items_kept += other.kept;
        self.items_new += other.new;
        self.items_changed += other.changed;
        self.items_cancelled += other.cancelled;
    }
}

#[derive(Default)]
struct QueryCounts {
    seen: u32,
    kept: u32,
    new: u32,
    changed: u32,
    cancelled: u32,
}

/// Imports for every firm, one firm at a time.
pub async fn import_all_firms(source: &dyn PublicationSource, plan: &ImportPlan) -> laravel::Result<ImportSummary> {
    let firms = Firm::query().order_by(Firm::id.asc()).get().await?;
    let mut total = ImportSummary::default();

    for firm in firms {
        let summary = import_for_firm(source, firm.id, plan).await?;
        total.queries += summary.queries;
        total.failed_queries += summary.failed_queries;
        total.items_seen += summary.items_seen;
        total.items_kept += summary.items_kept;
        total.items_new += summary.items_new;
        total.items_changed += summary.items_changed;
        total.items_cancelled += summary.items_cancelled;
    }

    Ok(total)
}

/// Runs the firm's queries and stores what matches. A failed query is audited and does not stop the others.
pub async fn import_for_firm(
    source: &dyn PublicationSource,
    firm_id: i64,
    plan: &ImportPlan,
) -> laravel::Result<ImportSummary> {
    let matcher = Matcher::load(firm_id).await?;
    let mut summary = ImportSummary::default();

    for query in matcher.queries(plan) {
        summary.queries += 1;
        run_query(source, firm_id, &matcher, &query, &mut summary).await?;
    }

    Ok(summary)
}

/// Fetches one query, stores its items, and audits the run.
async fn run_query(
    source: &dyn PublicationSource,
    firm_id: i64,
    matcher: &Matcher,
    query: &SourceQuery,
    summary: &mut ImportSummary,
) -> laravel::Result<()> {
    let started_at = laravel::now().timestamp();
    let result = source.fetch(query).await;

    let mut counts = QueryCounts::default();
    let outcome = match result {
        Ok(fetched) => {
            for item in &fetched.items {
                counts.seen += 1;
                store(source.key(), firm_id, matcher, item, &mut counts).await?;
            }
            (fetched.http_status, fetched.requests, None)
        }
        Err(error) => {
            summary.failed_queries += 1;
            (error.http_status, 0, Some(error.to_string()))
        }
    };
    summary.add(&counts);

    record_run(firm_id, source.key(), query, started_at, outcome, &counts).await
}

async fn record_run(
    firm_id: i64,
    source_key: &str,
    query: &SourceQuery,
    started_at: Timestamp,
    (http_status, requests, error): (Option<u16>, u32, Option<String>),
    counts: &QueryCounts,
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
        requests: count(requests),
        items_seen: count(counts.seen),
        items_kept: count(counts.kept),
        items_new: count(counts.new),
        items_changed: count(counts.changed),
        items_cancelled: count(counts.cancelled),
        error,
    })
    .await?;
    Ok(())
}

/// Stores items found outside the targeted queries (the caderno reconciliation, #89) through the same matching,
/// sealing and storage. Call it only with items the firm has not stored yet. Returns how many were stored.
pub async fn import_items(source_key: &str, firm_id: i64, items: &[RawPublication]) -> laravel::Result<u32> {
    let matcher = Matcher::load(firm_id).await?;
    let mut counts = QueryCounts::default();
    for item in items {
        store(source_key, firm_id, &matcher, item, &mut counts).await?;
    }
    Ok(counts.new)
}

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

mod matcher;
mod store;
use matcher::*;
use store::*;

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;

    use super::*;

    #[test]
    fn the_recheck_window_spans_three_business_days() {
        // Thu 03/12/2026 → Mon 30/11/2026.
        assert_eq!(recheck_start(date(2026, 12, 3), 3), date(2026, 11, 30));
        // Mon 07/12/2026 → Wed 02/12/2026 (weekend skipped).
        assert_eq!(recheck_start(date(2026, 12, 7), 3), date(2026, 12, 2));
        // Thu 05/11/2026 → Fri 30/10/2026: Mon 02/11 is Finados (Lei 10.607/2002), a national holiday.
        assert_eq!(recheck_start(date(2026, 11, 5), 3), date(2026, 10, 30));
    }

    #[test]
    fn consecutive_weekly_case_catch_ups_leave_no_gap() {
        let previous = ImportPlan::daily(date(2026, 11, 30), true);
        let current = ImportPlan::daily(date(2026, 12, 7), true);

        let start = current.case_from.expect("case queries planned");
        assert!(start <= previous.to, "{start} must reach back to the previous Monday");
        assert_eq!(start, date(2026, 11, 29));
        assert_eq!(
            current.from,
            date(2026, 12, 2),
            "OAB queries keep the 3-business-day window"
        );
        assert_eq!(ImportPlan::daily(date(2026, 12, 8), false).case_from, None);
    }
}
