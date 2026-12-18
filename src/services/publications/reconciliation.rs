//! Daily caderno reconciliation (#89, ADR 0016 decision 3): a coverage check of the targeted queries (#27).
//!
//! For each tribunal where some firm has active cases, the day's caderno is downloaded once, its SHA-256 verified,
//! and scanned as a stream ([`super::caderno::scan`]). Only items matching a firm's CNJ numbers or (OAB number,
//! state) pairs are kept in memory; everything else is dropped as soon as it is read (LGPD Art. 6º III). After the
//! hash checks out, matched items the firm already stored count as "found by the targeted queries"; the others are
//! imported through the normal pipeline ([`import_items`]) and counted as "missed". Existing publications are never
//! re-stored from the caderno, so a caderno copy that differs in some field never creates a spurious revision.

mod source;

use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use laravel::model::create;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::Value;

use super::caderno::{CadernoError, CadernoMeta, ChannelReader, ScanStats, scan};
use super::djen::{SOURCE_KEY, parse_item};
use super::import::import_items;
use super::{RawPublication, SourceError};
use crate::models::caderno_run::{RUN_EMPTY, RUN_FAILED, RUN_HASH_MISMATCH, RUN_OK};
use crate::models::{CadernoRun, Firm, LegalCase, MemberOabRegistration, Publication};
use crate::support::deadlines::CourtRef;
use crate::support::oab::{normalize_number, normalize_section};
use crate::support::tribunals::djen_acronym;

const QUERY_KIND: &str = "caderno";
/// Chunks waiting between the download and the scan.
const CHANNEL_CHUNKS: usize = 16;

pub use source::{CadernoSource, DjenCadernoSource, FakeCadernoSource};

/// A firm's matching keys, held in memory so 200k items never cost a query each.
#[derive(Clone, Debug, Default)]
pub struct FirmKeys {
    pub firm_id: i64,
    /// 20-digit CNJ numbers of every case of the firm (sealed ones through `LegalCase::text()`).
    pub case_digits: HashSet<String>,
    /// Active members' (number, state) pairs.
    pub oab_pairs: HashSet<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MatchedBy {
    Cnj,
    Oab,
}

impl FirmKeys {
    /// System-level: no user, so sealed cases count too; nothing here is shown to anyone.
    pub async fn load(firm_id: i64) -> laravel::Result<Self> {
        let case_digits = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id))
            .get()
            .await?
            .into_iter()
            .filter_map(|c| c.text().case_number)
            .map(|n| n.chars().filter(char::is_ascii_digit).collect::<String>())
            .filter(|d| d.len() == 20)
            .collect();
        let oab_pairs = MemberOabRegistration::active_pairs(firm_id)
            .await?
            .into_iter()
            .map(|r| (r.number, r.state))
            .collect();

        Ok(Self {
            firm_id,
            case_digits,
            oab_pairs,
        })
    }

    /// Cheap check on the raw item: CNJ number first, then the recipient lawyers' OAB pairs (as the import does).
    fn matches(&self, item: &Value) -> Option<MatchedBy> {
        let digits: String = item["numero_processo"]
            .as_str()
            .or_else(|| item["numeroprocessocommascara"].as_str())
            .unwrap_or_default()
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if digits.len() == 20 && self.case_digits.contains(&digits) {
            return Some(MatchedBy::Cnj);
        }

        let oab = item["destinatarioadvogados"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|entry| {
                let lawyer = &entry["advogado"];
                let number = lawyer["numero_oab"].as_str().and_then(normalize_number);
                let state = lawyer["uf_oab"].as_str().and_then(normalize_section);
                number.zip(state).is_some_and(|pair| self.oab_pairs.contains(&pair))
            });
        oab.then_some(MatchedBy::Oab)
    }
}

/// What one firm got from one caderno.
#[derive(Default)]
struct FirmMatches {
    items: Vec<RawPublication>,
    by_cnj: u32,
    by_oab: u32,
}

/// Outcome of one tribunal's caderno, before it is split per firm.
struct ScanOutcome {
    meta: Option<CadernoMeta>,
    status: &'static str,
    items_scanned: u64,
    bytes: u64,
    hash_ok: Option<bool>,
    error: Option<&'static str>,
    matches: Vec<FirmMatches>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconciliationSummary {
    pub tribunals: u32,
    pub runs: u32,
    pub missed: u32,
}

/// Tribunals (DJEN acronyms) where each firm has active cases, from their CNJ numbers (sealed cases included).
pub async fn tribunals_by_firm() -> laravel::Result<BTreeMap<String, Vec<i64>>> {
    let mut map: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let firms = Firm::query().order_by(Firm::id.asc()).get().await?;
    for firm in firms {
        let cases = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm.id) & LegalCase::status.eq("active"))
            .get()
            .await?;
        let mut acronyms: Vec<String> = cases
            .iter()
            .filter_map(|c| c.text().case_number.as_deref().and_then(CourtRef::parse))
            .filter_map(|court| djen_acronym(&CourtRef::new(court.segment?, court.tribunal?)))
            .collect();
        acronyms.sort();
        acronyms.dedup();
        for acronym in acronyms {
            map.entry(acronym).or_default().push(firm.id);
        }
    }
    Ok(map)
}

/// Reconciles `date`'s cadernos for every tribunal where a firm has active cases.
pub async fn reconcile_all(source: &dyn CadernoSource, date: Date) -> laravel::Result<ReconciliationSummary> {
    let mut summary = ReconciliationSummary::default();
    for (tribunal, firm_ids) in tribunals_by_firm().await? {
        summary.tribunals += 1;
        let runs = reconcile_tribunal(source, &tribunal, date, &firm_ids).await?;
        summary.runs += runs.len() as u32;
        summary.missed += runs.iter().map(|r| r.items_missed as u32).sum::<u32>();
    }
    Ok(summary)
}

/// Downloads and scans one tribunal's caderno once, for all `firm_ids`, and writes one audit row per firm.
pub async fn reconcile_tribunal(
    source: &dyn CadernoSource,
    tribunal: &str,
    date: Date,
    firm_ids: &[i64],
) -> laravel::Result<Vec<CadernoRun>> {
    let started_at = laravel::now().timestamp();
    let clock = Instant::now();
    let mut keys = Vec::with_capacity(firm_ids.len());
    for firm_id in firm_ids {
        keys.push(FirmKeys::load(*firm_id).await?);
    }

    let outcome = scan_tribunal(source, tribunal, date, keys.clone()).await;

    let mut runs = Vec::with_capacity(keys.len());
    for (index, firm) in keys.iter().enumerate() {
        let matches = outcome.matches.get(index);
        let counts = import_firm_matches(firm.firm_id, matches, outcome.status == RUN_OK).await?;
        let run = record_firm_run(
            firm.firm_id,
            tribunal,
            date,
            &outcome,
            matches,
            counts,
            (started_at, clock),
        );
        runs.push(run.await?);
    }

    Ok(runs)
}

/// Imports the firm's matched items that it has not stored yet. Returns (already imported, missed).
async fn import_firm_matches(
    firm_id: i64,
    matches: Option<&FirmMatches>,
    scan_ok: bool,
) -> laravel::Result<(u32, u32)> {
    let Some(matches) = matches.filter(|_| scan_ok) else {
        return Ok((0, 0));
    };
    let (existing, new) = split_existing(firm_id, &matches.items).await?;
    let missed = import_items(SOURCE_KEY, firm_id, &new).await?;
    Ok((existing, missed))
}

/// Writes one audit row for a firm's share of a tribunal's caderno.
async fn record_firm_run(
    firm_id: i64,
    tribunal: &str,
    date: Date,
    outcome: &ScanOutcome,
    matches: Option<&FirmMatches>,
    (already, missed): (u32, u32),
    (started_at, clock): (Timestamp, Instant),
) -> laravel::Result<CadernoRun> {
    create!(CadernoRun {
        firm_id,
        tribunal: tribunal.to_string(),
        caderno_date: date,
        caderno_version: outcome.meta.as_ref().map(|m| m.version),
        status: outcome.status.to_string(),
        items_scanned: i64::try_from(outcome.items_scanned).unwrap_or(i64::MAX),
        items_matched: count(matches.map_or(0, |m| m.items.len() as u32)),
        matched_by_cnj: count(matches.map_or(0, |m| m.by_cnj)),
        matched_by_oab: count(matches.map_or(0, |m| m.by_oab)),
        items_already_imported: count(already),
        items_missed: count(missed),
        bytes: i64::try_from(outcome.bytes).unwrap_or(i64::MAX),
        duration_ms: i64::try_from(clock.elapsed().as_millis()).unwrap_or(i64::MAX),
        hash_ok: outcome.hash_ok,
        error: outcome.error.map(ToString::to_string),
        started_at,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await
}

async fn scan_tribunal(source: &dyn CadernoSource, tribunal: &str, date: Date, keys: Vec<FirmKeys>) -> ScanOutcome {
    let meta = match source.metadata(tribunal, date).await {
        Ok(meta) => meta,
        Err(error) => return failed_outcome(None, RUN_FAILED, error.reason),
    };
    if !meta.has_file() {
        return ScanOutcome {
            error: None,
            ..failed_outcome(Some(meta), RUN_EMPTY, "")
        };
    }

    let (sender, receiver) = tokio::sync::mpsc::channel::<Vec<u8>>(CHANNEL_CHUNKS);
    let scanner = spawn_scan(keys, receiver);
    let downloaded = source.download(&meta, sender).await;
    let Ok((stats, matches)) = scanner.await else {
        return failed_outcome(Some(meta), RUN_FAILED, "scan aborted");
    };

    if let Err(error) = downloaded {
        return failed_outcome(Some(meta), RUN_FAILED, error.reason);
    }
    let stats = match stats {
        Ok(stats) => stats,
        Err(error) => return failed_outcome(Some(meta), RUN_FAILED, scan_reason(error)),
    };
    verified_outcome(meta, stats, matches)
}

/// Scans the downloaded caderno on a blocking thread, tallying every item into the firms it matches.
fn spawn_scan(
    keys: Vec<FirmKeys>,
    receiver: tokio::sync::mpsc::Receiver<Vec<u8>>,
) -> tokio::task::JoinHandle<(Result<ScanStats, CadernoError>, Vec<FirmMatches>)> {
    tokio::task::spawn_blocking(move || {
        let mut matches: Vec<FirmMatches> = keys.iter().map(|_| FirmMatches::default()).collect();
        let stats = scan(ChannelReader::new(receiver), |item| tally(&keys, &mut matches, item));
        (stats, matches)
    })
}

fn tally(keys: &[FirmKeys], matches: &mut [FirmMatches], item: &Value) {
    for (firm, found) in keys.iter().zip(matches.iter_mut()) {
        let Some(by) = firm.matches(item) else {
            continue;
        };
        let Some(parsed) = parse_item(item) else {
            continue;
        };
        match by {
            MatchedBy::Cnj => found.by_cnj += 1,
            MatchedBy::Oab => found.by_oab += 1,
        }
        found.items.push(parsed);
    }
}

/// A scan that did not produce usable matches: no items kept, the given status and reason.
fn failed_outcome(meta: Option<CadernoMeta>, status: &'static str, error: &'static str) -> ScanOutcome {
    ScanOutcome {
        meta,
        status,
        items_scanned: 0,
        bytes: 0,
        hash_ok: None,
        error: Some(error),
        matches: Vec::new(),
    }
}

/// Checks the file's SHA-256 against the metadata. Matches from an unverified file are dropped.
fn verified_outcome(meta: CadernoMeta, stats: ScanStats, matches: Vec<FirmMatches>) -> ScanOutcome {
    let hash_ok = meta.sha256.as_deref() == Some(stats.sha256.as_str());
    if !hash_ok {
        return ScanOutcome {
            items_scanned: stats.items,
            bytes: stats.bytes,
            hash_ok: Some(false),
            ..failed_outcome(Some(meta), RUN_HASH_MISMATCH, "SHA-256 mismatch")
        };
    }

    ScanOutcome {
        meta: Some(meta),
        status: RUN_OK,
        items_scanned: stats.items,
        bytes: stats.bytes,
        hash_ok: Some(true),
        error: None,
        matches,
    }
}

/// Splits matched items into those the firm already stored from DJEN and those it never saw.
async fn split_existing(firm_id: i64, items: &[RawPublication]) -> laravel::Result<(u32, Vec<RawPublication>)> {
    let mut existing = 0;
    let mut new = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        if !seen.insert(item.source_id.clone()) {
            continue;
        }
        let stored = Publication::query()
            .filter(
                Publication::firm_id.eq(firm_id)
                    & Publication::source.eq(SOURCE_KEY)
                    & Publication::source_id.eq(item.source_id.clone()),
            )
            .exists()
            .await?;
        if stored {
            existing += 1;
        } else {
            new.push(item.clone());
        }
    }
    Ok((existing, new))
}

fn scan_reason(error: CadernoError) -> &'static str {
    error.reason()
}

pub(super) fn error(http_status: Option<u16>, reason: &'static str) -> SourceError {
    SourceError {
        query_kind: QUERY_KIND,
        http_status,
        reason,
    }
}

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}
