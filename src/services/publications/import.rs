//! Import pipeline: targeted queries per firm, matching, idempotent storage and audit rows (ADR 0013).
//!
//! LGPD (Art. 6º III, necessidade): only items that match one of the firm's CNJ numbers or (OAB number, state)
//! pairs are stored. Everything else is dropped in memory and only counted in the audit row.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use super::{PublicationSource, RawPublication, SourceQuery};
use crate::models::deadline::court_calendar;
use crate::models::publication::{MATCH_CNJ_NUMBER, MATCH_OAB, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::{
    Firm, LegalCase, MemberOabRegistration, Publication, PublicationImportRun, PublicationRevision, record_activity,
};
use crate::support::deadlines::{self, CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind, is_excluded};

/// Business days re-queried on every run, to pick up late items and cancellations (spike 0007 §1.2:
/// cancellations "Pode levar algumas horas para refletir em todas as pesquisas").
pub const RECHECK_BUSINESS_DAYS: u32 = 3;

pub const SUBJECT_TYPE: &str = "Publication";

/// Case statuses whose CNJ numbers are queried directly.
const QUERIED_CASE_STATUSES: &[&str] = &["active", "suspended"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportPlan {
    pub from: Date,
    pub to: Date,
    /// CNJ-number queries are a weekly catch-up (spike 0007, pipeline step 2); OAB queries run every day.
    pub include_case_queries: bool,
}

impl ImportPlan {
    /// The daily plan: from [`RECHECK_BUSINESS_DAYS`] business days before `today` up to `today`.
    pub fn daily(today: Date, include_case_queries: bool) -> Self {
        Self {
            from: recheck_start(today, RECHECK_BUSINESS_DAYS),
            to: today,
            include_case_queries,
        }
    }
}

/// Walks back `business_days` business days (national calendar; weekends and national holidays skipped).
pub fn recheck_start(today: Date, business_days: u32) -> Date {
    let calendar = court_calendar();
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

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The firm's matching keys: CNJ numbers of its cases, then active members' (OAB number, state) pairs.
struct Matcher {
    /// CNJ digits to case id.
    cases: HashMap<String, i64>,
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
        let mut cases = HashMap::new();
        let mut queried_cases = BTreeSet::new();
        for legal_case in cases_with_numbers(firm_id).await? {
            let Some(number) = &legal_case.case_number else {
                continue;
            };
            let digits: String = number.chars().filter(char::is_ascii_digit).collect();
            if digits.len() != 20 {
                continue;
            }
            if QUERIED_CASE_STATUSES.contains(&legal_case.status.as_str()) {
                queried_cases.insert(digits.clone());
            }
            cases.entry(digits).or_insert(legal_case.id);
        }

        let oab_pairs = MemberOabRegistration::active_pairs(firm_id)
            .await?
            .into_iter()
            .map(|r| ((r.number, r.state), r.user_id))
            .collect();

        Ok(Self {
            cases,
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

        if plan.include_case_queries {
            queries.extend(self.queried_cases.iter().map(|digits| SourceQuery::ByCaseNumber {
                digits: digits.clone(),
                from: plan.from,
                to: plan.to,
            }));
        }

        queries
    }

    /// CNJ number first, then OAB pairs (spike 0007, matching steps 1 and 2).
    fn find(&self, item: &RawPublication) -> Option<Match> {
        if let Some(case_id) = item.case_digits().and_then(|digits| self.cases.get(&digits)) {
            return Some(Match::Case(*case_id));
        }

        item.lawyers.iter().find_map(|lawyer| {
            let key = (lawyer.number.clone()?, lawyer.state.clone()?);
            self.oab_pairs.get(&key).map(|user_id| Match::Oab(*user_id))
        })
    }

    fn case_for(&self, item: &RawPublication) -> Option<i64> {
        item.case_digits().and_then(|digits| self.cases.get(&digits).copied())
    }

    fn suggested_user(&self, item: &RawPublication) -> Option<i64> {
        item.lawyers.iter().find_map(|lawyer| {
            let key = (lawyer.number.clone()?, lawyer.state.clone()?);
            self.oab_pairs.get(&key).copied()
        })
    }
}

/// System-level lookup of the firm's cases that have a CNJ number, sealed ones included: matching must still
/// link a sealed case's publications, while who may *see* them is decided by the inbox's visibility function.
// TODO(#28): use the blind-index lookup once sealed case numbers are encrypted.
async fn cases_with_numbers(firm_id: i64) -> laravel::Result<Vec<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::case_number.is_not_null())
        .order_by(LegalCase::id.asc())
        .get()
        .await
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
            let Some(found) = matcher.find(item) else {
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
    let (publication_date, rule_version) = publication_date(item);
    let now = laravel::now().timestamp();

    let publication = create!(Publication {
        firm_id,
        source: source_key,
        source_id: item.source_id.clone(),
        source_hash: item.source_hash.clone(),
        source_url: item.source_url.clone(),
        tribunal: item.tribunal.clone(),
        court_unit: item.court_unit.clone(),
        court_unit_source_id: item.court_unit_source_id.clone(),
        case_number: item.case_number.clone(),
        communication_type: item.communication_type.clone(),
        document_type: item.document_type.clone(),
        procedural_class: item.procedural_class.clone(),
        medium: item.medium.clone(),
        availability_date: item.availability_date,
        publication_date,
        publication_rule_version: rule_version,
        raw_text: item.text.clone(),
        raw_payload: item.payload.clone(),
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
    let late_case = (publication.legal_case_id.is_none() && publication.status == STATUS_UNMATCHED)
        .then(|| matcher.case_for(item))
        .flatten();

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

        create!(PublicationRevision {
            firm_id: publication.firm_id,
            publication_id: publication.id,
            raw_payload: publication.raw_payload.clone(),
            content_sha256: publication.content_sha256.clone(),
        })
        .await?;

        let (publication_date, rule_version) = publication_date(item);
        update!(publication {
            source_hash: item.source_hash.clone(),
            source_url: item.source_url.clone(),
            court_unit: item.court_unit.clone(),
            communication_type: item.communication_type.clone(),
            document_type: item.document_type.clone(),
            procedural_class: item.procedural_class.clone(),
            availability_date: item.availability_date,
            publication_date: publication_date,
            publication_rule_version: rule_version,
            raw_text: item.text.clone(),
            raw_payload: item.payload.clone(),
            content_sha256: item.content_sha256.clone(),
            source_active: !item.is_cancelled(),
            cancelled_on: item.cancelled_on,
            cancellation_reason: item.cancellation_reason.clone(),
            last_seen_at: now,
        })
        .await?;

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
    }

    if let Some(case_id) = late_case {
        update!(publication {
            legal_case_id: Some(case_id),
            match_reason: Some(MATCH_CNJ_NUMBER.to_string()),
            status: STATUS_MATCHED,
            last_seen_at: now,
        })
        .await?;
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

/// Publication date via the deadline engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º: "o primeiro dia
/// útil seguinte ao da disponibilização"), with the court from the CNJ number. Never computed by hand.
pub fn publication_date(item: &RawPublication) -> (Option<Date>, Option<String>) {
    let request = DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::Availability,
        trigger_date: item.availability_date,
        length: 1,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        court: item
            .case_number
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default(),
        soft_offset_days: 0,
    };

    match deadlines::calculate(&request, &court_calendar()) {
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
}
