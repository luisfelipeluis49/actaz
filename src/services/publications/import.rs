//! Import pipeline: targeted queries per firm, matching, idempotent storage and audit rows (ADR 0013).
//!
//! LGPD (Art. 6º III, necessidade): only items that match one of the firm's CNJ numbers or (OAB number, state)
//! pairs are stored. Everything else is dropped in memory and only counted in the audit row.

use std::collections::{BTreeMap, BTreeSet};

use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::{PublicationSource, RawPublication, SourceQuery};
use crate::models::deadline::court_calendar;
use crate::models::publication::{MATCH_CNJ_NUMBER, MATCH_OAB, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::publication_review::flag_derived_deadlines;
use crate::models::{
    Firm, LegalCase, MemberOabRegistration, Publication, PublicationImportRun, PublicationRevision,
    publication::{PublicationContent, SealedPayload},
    record_activity,
};
use crate::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, NationalCalendar, TriggerKind, is_excluded,
};

/// Business days re-queried on every run, to pick up late items and cancellations (spike 0007 §1.2:
/// cancellations "Pode levar algumas horas para refletir em todas as pesquisas").
pub const RECHECK_BUSINESS_DAYS: u32 = 3;

pub const SUBJECT_TYPE: &str = "Publication";

/// Calendar days covered by the weekly CNJ-number catch-up: a full week plus a margin for one failed run.
pub const CASE_CATCH_UP_DAYS: i32 = 8;

/// Case statuses whose CNJ numbers are queried directly.
const QUERIED_CASE_STATUSES: &[&str] = &["active", "suspended"];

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
        let started_at = laravel::now().timestamp();
        let result = source.fetch(&query).await;
        let (from, to) = query.range();

        let mut counts = QueryCounts::default();
        let (http_status, requests, error) = match result {
            Ok(fetched) => {
                for item in &fetched.items {
                    counts.seen += 1;
                    store(source.key(), firm_id, &matcher, item, &mut counts).await?;
                }
                (fetched.http_status, fetched.requests, None)
            }
            Err(error) => {
                summary.failed_queries += 1;
                (error.http_status, 0, Some(error.to_string()))
            }
        };
        summary.add(&counts);

        create!(PublicationImportRun {
            firm_id,
            source: source.key(),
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
    }

    Ok(summary)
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

/// The firm's matching keys: CNJ numbers of its cases, then active members' (OAB number, state) pairs.
struct Matcher {
    firm_id: i64,
    /// CNJ digits of cases whose numbers are queried.
    queried_cases: BTreeSet<String>,
    /// (number, state) to the member holding it.
    oab_pairs: BTreeMap<(String, String), i64>,
}

enum Match {
    Case(i64),
    Oab(i64),
}

impl Matcher {
    async fn load(firm_id: i64) -> laravel::Result<Self> {
        let queried_cases = queried_case_numbers(firm_id)
            .await?
            .into_iter()
            .map(|number| number.chars().filter(char::is_ascii_digit).collect::<String>())
            .filter(|digits| digits.len() == 20)
            .collect();

        let oab_pairs = MemberOabRegistration::active_pairs(firm_id)
            .await?
            .into_iter()
            .map(|r| ((r.number, r.state), r.user_id))
            .collect();

        Ok(Self {
            firm_id,
            queried_cases,
            oab_pairs,
        })
    }

    fn queries(&self, plan: &ImportPlan) -> Vec<SourceQuery> {
        let mut queries: Vec<SourceQuery> = self
            .oab_pairs
            .keys()
            .map(|(number, state)| SourceQuery::ByOab {
                number: number.clone(),
                state: state.clone(),
                from: plan.from,
                to: plan.to,
            })
            .collect();

        if let Some(case_from) = plan.case_from {
            queries.extend(self.queried_cases.iter().map(|digits| SourceQuery::ByCaseNumber {
                digits: digits.clone(),
                from: case_from,
                to: plan.to,
            }));
        }

        queries
    }

    /// CNJ number first, then OAB pairs (spike 0007, matching steps 1 and 2).
    async fn find(&self, item: &RawPublication) -> laravel::Result<Option<Match>> {
        if let Some(case_id) = self.case_for(item).await? {
            return Ok(Some(Match::Case(case_id)));
        }

        Ok(self.suggested_user(item).map(Match::Oab))
    }

    async fn case_for(&self, item: &RawPublication) -> laravel::Result<Option<i64>> {
        let Some(number) = &item.case_number else {
            return Ok(None);
        };
        Ok(find_case_by_cnj(self.firm_id, number).await?.map(|c| c.id))
    }

    fn suggested_user(&self, item: &RawPublication) -> Option<i64> {
        item.lawyers.iter().find_map(|lawyer| {
            let key = (lawyer.number.clone()?, lawyer.state.clone()?);
            self.oab_pairs.get(&key).copied()
        })
    }
}

/// The firm's case with this (masked) CNJ number, sealed ones included. System-level, with no user: matching must
/// still link a sealed case's publications; who may *see* them is decided by the inbox's `visible_cases`.
/// Sealed cases store no plain number, so this matches through #28's blind index (`LegalCase::cnj_condition`).
async fn find_case_by_cnj(firm_id: i64, case_number: &str) -> laravel::Result<Option<LegalCase>> {
    let Ok(number) = crate::support::cnj::CnjNumber::parse(case_number) else {
        return Ok(None);
    };
    LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::cnj_condition(firm_id, &number)?)
        .order_by(LegalCase::id.asc())
        .first()
        .await
}

/// Masked CNJ numbers of the firm's active and suspended cases, for the weekly catch-up queries.
/// Sealed cases' numbers are read through `LegalCase::text()` (#28): their plain column is NULL.
async fn queried_case_numbers(firm_id: i64) -> laravel::Result<Vec<String>> {
    Ok(LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(firm_id)
                & (LegalCase::case_number.is_not_null() | LegalCase::is_sealed.eq(true))
                & LegalCase::status.is_in(QUERIED_CASE_STATUSES.iter().copied()),
        )
        .order_by(LegalCase::id.asc())
        .get()
        .await?
        .into_iter()
        .filter_map(|c| c.text().case_number)
        .collect())
}

async fn store(
    source_key: &str,
    firm_id: i64,
    matcher: &Matcher,
    item: &RawPublication,
    counts: &mut QueryCounts,
) -> laravel::Result<()> {
    let existing = Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::source.eq(source_key)
                & Publication::source_id.eq(item.source_id.clone()),
        )
        .first()
        .await?;

    match existing {
        Some(publication) => {
            counts.kept += 1;
            refresh(publication, matcher, item, counts).await
        }
        None => {
            let Some(found) = matcher.find(item).await? else {
                return Ok(());
            };
            counts.kept += 1;
            counts.new += 1;
            if item.is_cancelled() {
                counts.cancelled += 1;
            }
            insert(source_key, firm_id, matcher, found, item).await
        }
    }
}

async fn insert(
    source_key: &str,
    firm_id: i64,
    matcher: &Matcher,
    found: Match,
    item: &RawPublication,
) -> laravel::Result<()> {
    let (legal_case_id, match_reason, status, suggested_user_id) = match found {
        Match::Case(case_id) => (
            Some(case_id),
            MATCH_CNJ_NUMBER,
            STATUS_MATCHED,
            matcher.suggested_user(item),
        ),
        Match::Oab(user_id) => (None, MATCH_OAB, STATUS_UNMATCHED, Some(user_id)),
    };
    let (publication_date, rule_version) = publication_date(firm_id, item).await;
    let now = laravel::now().timestamp();
    // A sealed case's publication is encrypted before its first write, so no plaintext row ever exists (#28).
    let sealed = Publication::case_is_sealed(firm_id, legal_case_id).await?;
    let (plain, sealed_content) = content_of(item).stored(sealed);

    let mut publication = create!(Publication {
        firm_id,
        source: source_key,
        source_id: item.source_id.clone(),
        source_hash: plain.source_hash,
        source_url: plain.source_url,
        tribunal: item.tribunal.clone(),
        court_unit: item.court_unit.clone(),
        court_unit_source_id: item.court_unit_source_id.clone(),
        case_number: plain.case_number,
        communication_type: item.communication_type.clone(),
        document_type: item.document_type.clone(),
        procedural_class: item.procedural_class.clone(),
        medium: item.medium.clone(),
        availability_date: item.availability_date,
        publication_date,
        publication_rule_version: rule_version,
        raw_text: plain.raw_text,
        raw_payload: plain.raw_payload,
        sealed_content: sealed_content,
        content_sha256: item.content_sha256.clone(),
        source_active: !item.is_cancelled(),
        cancelled_on: item.cancelled_on,
        cancellation_reason: item.cancellation_reason.clone(),
        legal_case_id,
        match_reason: Some(match_reason.to_string()),
        suggested_user_id,
        status,
        first_seen_at: now,
        last_seen_at: now,
    })
    .await?;
    publication.sync_sealing().await?;
    if publication.sealed_content.is_none() && publication.status != "discarded" {
        let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
            firm_id,
            source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
            source_id: publication.id,
        })
        .await;
    }

    record_activity(
        Some(firm_id),
        None,
        "publication.imported",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({
            "source": source_key,
            "match_reason": match_reason,
            "legal_case_id": legal_case_id,
            "cancelled": item.is_cancelled(),
        }),
    )
    .await?;

    Ok(())
}

/// Same content: only `last_seen_at`. Changed content: keep the previous payload as a revision, then update.
async fn refresh(
    mut publication: Publication,
    matcher: &Matcher,
    item: &RawPublication,
    counts: &mut QueryCounts,
) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();
    let late_case = if publication.legal_case_id.is_none() && publication.status == STATUS_UNMATCHED {
        matcher.case_for(item).await?
    } else {
        None
    };

    if publication.content_sha256 == item.content_sha256 && late_case.is_none() {
        update!(publication { last_seen_at: now }).await?;
        return Ok(());
    }

    if publication.content_sha256 != item.content_sha256 {
        counts.changed += 1;
        let newly_cancelled = item.is_cancelled() && !publication.is_cancelled();
        if newly_cancelled {
            counts.cancelled += 1;
        }

        let previous_sha256 = publication.content_sha256.clone();
        let previous_payload = publication.content().raw_payload;
        let sealed = publication.sealed_content.is_some();
        create!(PublicationRevision {
            firm_id: publication.firm_id,
            publication_id: publication.id,
            raw_payload: if sealed { json!({}) } else { previous_payload.clone() },
            sealed_payload: sealed.then(|| SealedPayload(previous_payload)),
            content_sha256: publication.content_sha256.clone(),
        })
        .await?;

        let (publication_date, rule_version) = publication_date(publication.firm_id, item).await;
        update!(publication {
            court_unit: item.court_unit.clone(),
            communication_type: item.communication_type.clone(),
            document_type: item.document_type.clone(),
            procedural_class: item.procedural_class.clone(),
            availability_date: item.availability_date,
            publication_date: publication_date,
            publication_rule_version: rule_version,
            content_sha256: item.content_sha256.clone(),
            source_active: !item.is_cancelled(),
            cancelled_on: item.cancelled_on,
            cancellation_reason: item.cancellation_reason.clone(),
            last_seen_at: now,
        })
        .await?;
        // Plain or encrypted, as the linked case requires (#28); `sync_sealing` then covers the new revision.
        let content = PublicationContent {
            case_number: publication.real_case_number(),
            ..content_of(item)
        };
        publication.write_content(content, sealed).await?;
        publication.sync_sealing().await?;
        if publication.sealed_content.is_none() && publication.status != "discarded" {
            let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
                firm_id: publication.firm_id,
                source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
                source_id: publication.id,
            })
            .await;
        }

        record_activity(
            Some(publication.firm_id),
            None,
            if newly_cancelled {
                "publication.cancelled"
            } else {
                "publication.revised"
            },
            Some(SUBJECT_TYPE),
            Some(publication.id),
            json!({ "source": publication.source }),
        )
        .await?;
        // Deadlines created from it are flagged for a lawyer's decision, never changed here (#91)...
        flag_derived_deadlines(&publication, &previous_sha256, item.is_cancelled()).await?;
    }

    if let Some(case_id) = late_case {
        update!(publication {
            legal_case_id: Some(case_id),
            match_reason: Some(MATCH_CNJ_NUMBER.to_string()),
            status: STATUS_MATCHED,
            last_seen_at: now,
        })
        .await?;
        publication.sync_sealing().await?;
        record_activity(
            Some(publication.firm_id),
            None,
            "publication.matched",
            Some(SUBJECT_TYPE),
            Some(publication.id),
            json!({ "legal_case_id": case_id, "match_reason": MATCH_CNJ_NUMBER }),
        )
        .await?;
    }

    Ok(())
}

/// The content a sealed case's publication keeps encrypted (`Publication::content`).
fn content_of(item: &RawPublication) -> PublicationContent {
    PublicationContent {
        raw_text: item.text.clone(),
        raw_payload: item.payload.clone(),
        case_number: item.case_number.clone(),
        source_url: item.source_url.clone(),
        source_hash: item.source_hash.clone(),
    }
}

/// Publication date via the deadline engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º: "o primeiro dia
/// útil seguinte ao da disponibilização"), with the court from the CNJ number. Never computed by hand.
///
/// The only place the import touches the court calendar: the firm's per-court calendar (#25), so local holidays
/// and suspensions move the publication date too.
pub async fn publication_date(firm_id: i64, item: &RawPublication) -> (Option<Date>, Option<String>) {
    let request = DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::Availability,
        trigger_date: item.availability_date,
        length: 1,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: item
            .case_number
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default(),
        soft_offset_days: 0,
        alternate_trigger: None,
    };

    let Ok(calendar) = court_calendar(firm_id, &request.court, request.trigger_date).await else {
        return (None, None);
    };
    match calendar.calculate(&request) {
        Ok(calculation) => (calculation.publication_date, Some(calculation.rule_version)),
        Err(_) => (None, None),
    }
}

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
