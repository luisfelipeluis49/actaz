//! Daily caderno reconciliation (#89, ADR 0016 decision 3): a coverage check of the targeted queries (#27).
//!
//! For each tribunal where some firm has active cases, the day's caderno is downloaded once, its SHA-256 verified,
//! and scanned as a stream ([`super::caderno::scan`]). Only items matching a firm's CNJ numbers or (OAB number,
//! state) pairs are kept in memory; everything else is dropped as soon as it is read (LGPD Art. 6º III). After the
//! hash checks out, matched items the firm already stored count as "found by the targeted queries"; the others are
//! imported through the normal pipeline ([`import_items`]) and counted as "missed". Existing publications are never
//! re-stored from the caderno, so a caderno copy that differs in some field never creates a spurious revision.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use laravel::http::client;
use laravel::model::create;
use laravel::stream::TryStreamExt;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::Value;

use super::caderno::{CadernoError, CadernoMeta, ChannelReader, scan};
use super::djen::{SOURCE_KEY, parse_item};
use super::import::import_items;
use super::rate_limiter::{RateLimiter, parse_remaining};
use super::{RawPublication, SourceError};
use crate::models::caderno_run::{RUN_EMPTY, RUN_FAILED, RUN_HASH_MISMATCH, RUN_OK};
use crate::models::{CadernoRun, Firm, LegalCase, MemberOabRegistration, Publication};
use crate::services::agents::BoxFuture;
use crate::support::deadlines::CourtRef;
use crate::support::oab::{normalize_number, normalize_section};
use crate::support::tribunals::djen_acronym;

const QUERY_KIND: &str = "caderno";
/// Chunks waiting between the download and the scan.
const CHANNEL_CHUNKS: usize = 16;

/// Where cadernos come from: DJEN in production, an in-memory ZIP in tests.
pub trait CadernoSource: Send + Sync {
    fn metadata<'a>(&'a self, tribunal: &'a str, date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>>;

    /// Streams the file into `sink`, chunk by chunk. Stops quietly if the receiver is gone.
    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>>;
}

pub struct DjenCadernoSource {
    base_url: String,
    limiter: Arc<RateLimiter>,
}

impl DjenCadernoSource {
    pub fn new(base_url: impl Into<String>, limiter: Arc<RateLimiter>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            limiter,
        }
    }

    async fn fetch_metadata(&self, tribunal: &str, date: Date) -> Result<CadernoMeta, SourceError> {
        let permit = self.limiter.acquire().await;
        let response = client::get(format!("{}/caderno/{tribunal}/{date}/D", self.base_url))
            .accept_json()
            .timeout(30.seconds())
            .await;
        let Ok(response) = response else {
            permit.record(0, None);
            return Err(error(None, "connection failed"));
        };
        let status = response.status().as_u16();
        permit.record(status, parse_remaining(response.header("x-ratelimit-remaining")));
        if !response.successful() {
            return Err(error(Some(status), "unexpected status"));
        }
        let body = response
            .json::<Value>()
            .map_err(|_| error(Some(status), "invalid JSON"))?;
        Ok(CadernoMeta::parse(&body))
    }

    async fn stream_file(
        &self,
        meta: &CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> Result<(), SourceError> {
        let Some(url) = meta.url.as_deref() else {
            return Err(error(None, "no file"));
        };
        // The presigned URL never reaches an error or a log...
        let Ok(response) = client::get(url).timeout(120.seconds()).stream().await else {
            return Err(error(None, "download failed"));
        };
        let status = response.status().as_u16();
        if !response.successful() {
            return Err(error(Some(status), "download failed"));
        }

        let mut chunks = response.chunks();
        loop {
            match chunks.try_next().await {
                Ok(Some(chunk)) => {
                    if sink.send(chunk.to_vec()).await.is_err() {
                        return Ok(());
                    }
                }
                Ok(None) => return Ok(()),
                Err(_) => return Err(error(Some(status), "download interrupted")),
            }
        }
    }
}

impl CadernoSource for DjenCadernoSource {
    fn metadata<'a>(&'a self, tribunal: &'a str, date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>> {
        Box::pin(self.fetch_metadata(tribunal, date))
    }

    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>> {
        Box::pin(self.stream_file(meta, sink))
    }
}

/// In-memory cadernos per tribunal, for tests and local development. Never holds real data.
#[derive(Default)]
pub struct FakeCadernoSource {
    files: BTreeMap<String, (CadernoMeta, Vec<u8>)>,
}

impl FakeCadernoSource {
    /// Adds a tribunal's file; `sha256` is what the metadata claims (pass a wrong one to test the check).
    pub fn with_file(mut self, tribunal: &str, zip: Vec<u8>, total: u64, sha256: &str) -> Self {
        let meta = CadernoMeta {
            status: "Processado".to_string(),
            version: 1,
            total,
            size_bytes: Some(zip.len() as u64),
            sha256: Some(sha256.to_string()),
            url: Some(format!("https://example.invalid/{tribunal}.zip")),
        };
        self.files.insert(tribunal.to_string(), (meta, zip));
        self
    }
}

impl CadernoSource for FakeCadernoSource {
    fn metadata<'a>(&'a self, tribunal: &'a str, _date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>> {
        let meta = self
            .files
            .get(tribunal)
            .map(|(meta, _)| meta.clone())
            .unwrap_or(CadernoMeta {
                status: "Sem comunicações".to_string(),
                version: 1,
                ..CadernoMeta::default()
            });
        Box::pin(async move { Ok(meta) })
    }

    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>> {
        Box::pin(async move {
            let Some((_, zip)) = self.files.values().find(|(m, _)| m.url == meta.url) else {
                return Err(error(Some(404), "no file"));
            };
            for chunk in zip.chunks(1000) {
                if sink.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
            Ok(())
        })
    }
}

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
        let (mut already, mut missed) = (0, 0);
        if outcome.status == RUN_OK
            && let Some(matches) = matches
        {
            let (existing, new) = split_existing(firm.firm_id, &matches.items).await?;
            already = existing;
            missed = import_items(SOURCE_KEY, firm.firm_id, &new).await?;
        }

        runs.push(
            create!(CadernoRun {
                firm_id: firm.firm_id,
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
            .await?,
        );
    }

    Ok(runs)
}

async fn scan_tribunal(source: &dyn CadernoSource, tribunal: &str, date: Date, keys: Vec<FirmKeys>) -> ScanOutcome {
    let failed = |meta: Option<CadernoMeta>, status, error| ScanOutcome {
        meta,
        status,
        items_scanned: 0,
        bytes: 0,
        hash_ok: None,
        error: Some(error),
        matches: Vec::new(),
    };

    let meta = match source.metadata(tribunal, date).await {
        Ok(meta) => meta,
        Err(error) => return failed(None, RUN_FAILED, error.reason),
    };
    if !meta.has_file() {
        return ScanOutcome {
            error: None,
            ..failed(Some(meta), RUN_EMPTY, "")
        };
    }

    let (sender, receiver) = tokio::sync::mpsc::channel::<Vec<u8>>(CHANNEL_CHUNKS);
    let scanner = tokio::task::spawn_blocking(move || {
        let mut matches: Vec<FirmMatches> = keys.iter().map(|_| FirmMatches::default()).collect();
        let stats = scan(ChannelReader::new(receiver), |item| {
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
        });
        (stats, matches)
    });
    let downloaded = source.download(&meta, sender).await;
    let Ok((stats, matches)) = scanner.await else {
        return failed(Some(meta), RUN_FAILED, "scan aborted");
    };

    if let Err(error) = downloaded {
        return failed(Some(meta), RUN_FAILED, error.reason);
    }
    let stats = match stats {
        Ok(stats) => stats,
        Err(error) => return failed(Some(meta), RUN_FAILED, scan_reason(error)),
    };

    let hash_ok = meta.sha256.as_deref() == Some(stats.sha256.as_str());
    if !hash_ok {
        // Matched items of an unverified file are dropped with the rest...
        return ScanOutcome {
            items_scanned: stats.items,
            bytes: stats.bytes,
            hash_ok: Some(false),
            ..failed(Some(meta), RUN_HASH_MISMATCH, "SHA-256 mismatch")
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

fn error(http_status: Option<u16>, reason: &'static str) -> SourceError {
    SourceError {
        query_kind: QUERY_KIND,
        http_status,
        reason,
    }
}

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}
