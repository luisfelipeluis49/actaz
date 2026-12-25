//! Tribunal freshness monitor (#90, ADR 0016 decision 2).
//!
//! DJEN lists every tribunal with the date it last sent a batch (`GET /api/v1/comunicacao/tribunal`,
//! `dataUltimoEnvio`, spike 0007 §1.2). If a tribunal stops sending, its publications silently go missing, so a
//! daily check stores those dates and the publications inbox and dashboard warn when a tribunal of the firm's active
//! cases has had no batch for N business days, counted with the #25 court calendar.

use laravel::http::client;
use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

use super::SourceError;
use super::import::QUERIED_CASE_STATUSES;
use super::rate_limiter::{RateLimiter, parse_remaining};
use crate::config::services::Djen;
use crate::models::deadline::court_calendar;
use crate::models::legal_case::CASE_TYPE_JUDICIAL;
use crate::models::{DjenTribunal, LegalCase};
use crate::support::deadlines::{CourtRef, is_excluded};
use crate::support::tribunals::djen_acronym;

/// Counting stops here: a tribunal this far behind is flagged anyway, and the walk stays bounded.
const MAX_COUNTED_DAYS: u32 = 60;
const QUERY_KIND: &str = "tribunal_list";
const FIRM_TIMEZONE: &str = "America/Sao_Paulo";

/// One tribunal of DJEN's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TribunalStatus {
    pub acronym: String,
    pub name: String,
    pub state: Option<String>,
    pub last_sent_on: Option<Date>,
}

/// Fetches DJEN's tribunal list through the process-wide limiter (ADR 0013 decision 2). Client errors are mapped to
/// a [`SourceError`], never propagated, so no URL or body reaches the logs (ADR 0013 decision 6).
/// Production passes [`super::rate_limiter::DJEN_LIMITER`].
pub async fn fetch_statuses(base_url: &str, limiter: &RateLimiter) -> Result<Vec<TribunalStatus>, SourceError> {
    let error = |http_status, reason| SourceError {
        query_kind: QUERY_KIND,
        http_status,
        reason,
    };

    let permit = limiter.acquire().await;
    let response = client::get(format!("{}/comunicacao/tribunal", base_url.trim_end_matches('/')))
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

    Ok(parse_statuses(&body))
}

/// Parses `[{ uf, nomeEstado, instituicoes: [{ sigla, nome, dataUltimoEnvio: "dd/MM/yyyy" }] }]`. A tribunal listed
/// under several states (TRF1, for instance) appears once. Unreadable entries are skipped.
pub fn parse_statuses(body: &Value) -> Vec<TribunalStatus> {
    let mut by_acronym: BTreeMap<String, TribunalStatus> = BTreeMap::new();

    for group in body.as_array().into_iter().flatten() {
        let state = group["uf"]
            .as_str()
            .map(str::trim)
            .filter(|uf| uf.len() == 2)
            .map(str::to_ascii_uppercase);
        for institution in group["instituicoes"].as_array().into_iter().flatten() {
            if let Some(status) = institution_status(&state, institution) {
                keep_latest(&mut by_acronym, status);
            }
        }
    }

    by_acronym.into_values().collect()
}

/// One institution's status, or `None` when it has no acronym.
fn institution_status(state: &Option<String>, institution: &Value) -> Option<TribunalStatus> {
    let acronym = institution["sigla"].as_str().map(str::trim).filter(|s| !s.is_empty())?;
    Some(TribunalStatus {
        acronym: acronym.chars().take(20).collect(),
        name: institution["nome"]
            .as_str()
            .unwrap_or(acronym)
            .chars()
            .take(255)
            .collect(),
        state: state.clone(),
        last_sent_on: institution["dataUltimoEnvio"].as_str().and_then(parse_br_date),
    })
}

/// Keeps one entry per acronym, with the latest `last_sent_on` seen across them.
fn keep_latest(by_acronym: &mut BTreeMap<String, TribunalStatus>, status: TribunalStatus) {
    by_acronym
        .entry(status.acronym.clone())
        .and_modify(|existing| {
            if status.last_sent_on > existing.last_sent_on {
                existing.last_sent_on = status.last_sent_on;
            }
        })
        .or_insert(status);
}

/// Upserts the statuses. Returns how many rows were written.
pub async fn store_statuses(statuses: &[TribunalStatus], checked_at: Timestamp) -> laravel::Result<usize> {
    for status in statuses {
        upsert_status(status, checked_at).await?;
    }
    Ok(statuses.len())
}

async fn upsert_status(status: &TribunalStatus, checked_at: Timestamp) -> laravel::Result<()> {
    let existing = DjenTribunal::query()
        .filter(DjenTribunal::acronym.eq(status.acronym.clone()))
        .first()
        .await?;
    match existing {
        Some(mut row) => {
            update!(row {
                name: status.name.clone(),
                state: status.state.clone(),
                last_sent_on: status.last_sent_on,
                checked_at: checked_at,
            })
            .await?;
        }
        None => {
            create!(DjenTribunal {
                acronym: status.acronym.clone(),
                name: status.name.clone(),
                state: status.state.clone(),
                last_sent_on: status.last_sent_on,
                checked_at,
            })
            .await?;
        }
    }
    Ok(())
}

/// A tribunal of the user's active cases that looks stale.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StaleTribunal {
    pub acronym: String,
    pub name: String,
    /// `None`: the tribunal is not in DJEN's list at all.
    pub last_sent_on: Option<Date>,
    /// Business days after `last_sent_on` and before today without a batch (capped at 60).
    pub business_days_without_batch: Option<u32>,
    /// Active cases of the user's visible cases in this tribunal.
    pub active_cases: usize,
}

/// [`stale_tribunals`] for today in São Paulo, with the configured threshold (`DJEN_FRESHNESS_BUSINESS_DAYS`).
pub async fn stale_tribunals_today(user_id: i64, firm_id: i64) -> laravel::Result<Vec<StaleTribunal>> {
    let threshold = laravel::config().section::<Djen>().freshness_business_days.max(1);
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    stale_tribunals(user_id, firm_id, today, threshold).await
}

/// Tribunals of the active cases this user may see (sealed cases, #28) that had no batch for `threshold` business
/// days. Empty until the first check has stored DJEN's list.
pub async fn stale_tribunals(
    user_id: i64,
    firm_id: i64,
    today: Date,
    threshold: u32,
) -> laravel::Result<Vec<StaleTribunal>> {
    if DjenTribunal::query().count().await? == 0 {
        return Ok(Vec::new());
    }

    let courts = active_courts(user_id, firm_id).await?;
    let mut stale = Vec::new();
    for (acronym, (court, active_cases)) in courts {
        if let Some(entry) = stale_entry(firm_id, acronym, &court, active_cases, threshold, today).await? {
            stale.push(entry);
        }
    }

    Ok(stale)
}

/// How many cases that this user may see are left out of the search by CNJ number, because no key opens the number (#519).
/// Their publications arrive only when they name a lawyer of the firm.
pub async fn unsearched_cases(user_id: i64, firm_id: i64) -> laravel::Result<usize> {
    let sealed = LegalCase::query()
        .filter(
            LegalCase::visible_to(user_id, firm_id)
                & LegalCase::is_sealed.eq(true)
                & LegalCase::case_type.eq(CASE_TYPE_JUDICIAL)
                & LegalCase::case_number_index.is_not_null()
                & LegalCase::status.is_in(QUERIED_CASE_STATUSES.iter().copied()),
        )
        .get()
        .await?;
    Ok(sealed.iter().filter(|case| case.has_unreadable_text()).count())
}

/// The courts of the user's visible active cases, keyed by DJEN acronym, with their active case counts.
async fn active_courts(user_id: i64, firm_id: i64) -> laravel::Result<BTreeMap<String, (CourtRef, usize)>> {
    let mut courts: BTreeMap<String, (CourtRef, usize)> = BTreeMap::new();
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::status.eq("active"))
        .get()
        .await?;
    for legal_case in cases {
        let Some(court) = legal_case.text().case_number.as_deref().and_then(CourtRef::parse) else {
            continue;
        };
        let court = CourtRef::new(court.segment.unwrap_or_default(), court.tribunal.unwrap_or_default());
        let Some(acronym) = djen_acronym(&court) else {
            continue;
        };
        courts.entry(acronym).or_insert((court, 0)).1 += 1;
    }
    Ok(courts)
}

/// `Some` when the tribunal has no batch recorded or its last batch is `threshold` business days old.
async fn stale_entry(
    firm_id: i64,
    acronym: String,
    court: &CourtRef,
    active_cases: usize,
    threshold: u32,
    today: Date,
) -> laravel::Result<Option<StaleTribunal>> {
    let row = DjenTribunal::query()
        .filter(DjenTribunal::acronym.eq(acronym.clone()))
        .first()
        .await?;
    let Some(row) = row else {
        return Ok(Some(StaleTribunal {
            name: acronym.clone(),
            acronym,
            last_sent_on: None,
            business_days_without_batch: None,
            active_cases,
        }));
    };
    let Some(last_sent_on) = row.last_sent_on else {
        return Ok(None);
    };
    let days = business_days_without_batch(firm_id, court, last_sent_on, today).await?;
    if days < threshold {
        return Ok(None);
    }
    Ok(Some(StaleTribunal {
        acronym,
        name: row.name,
        last_sent_on: Some(last_sent_on),
        business_days_without_batch: Some(days),
        active_cases,
    }))
}

/// Business days strictly between `last_sent_on` and `today`, counted with the firm's court calendar for the
/// tribunal (#25: national days, plus the tribunal's own entries where ActaZ has them). Today is not counted: its
/// batch may still arrive.
pub async fn business_days_without_batch(
    firm_id: i64,
    court: &CourtRef,
    last_sent_on: Date,
    today: Date,
) -> laravel::Result<u32> {
    let calendar = court_calendar(firm_id, court, last_sent_on).await?;
    let mut count = 0;
    let mut day = last_sent_on;

    while count < MAX_COUNTED_DAYS {
        let Ok(next) = day.checked_add(1.day()) else {
            break;
        };
        if next >= today {
            break;
        }
        day = next;
        if !is_excluded(&calendar, court, day) {
            count += 1;
        }
    }

    Ok(count)
}

fn parse_br_date(value: &str) -> Option<Date> {
    let mut parts = value.trim().split('/');
    let day: i8 = parts.next()?.parse().ok()?;
    let month: i8 = parts.next()?.parse().ok()?;
    let year: i16 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, month, day).ok()
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_the_tribunal_list_and_dedupes_tribunals_listed_in_several_states() {
        let body = json!([
            { "uf": "", "nomeEstado": "Nacional", "instituicoes": [
                { "sigla": "CNJ", "nome": "Conselho Nacional de Justiça", "dataUltimoEnvio": "08/07/2020" },
                { "sigla": "CJF", "nome": "Conselho da Justiça Federal", "dataUltimoEnvio": "03/12/2026", "active": true }
            ]},
            { "uf": "AC", "nomeEstado": "Acre", "instituicoes": [
                { "sigla": "TRF1", "nome": "TRF 1ª Região", "dataUltimoEnvio": "02/12/2026" }
            ]},
            { "uf": "AM", "nomeEstado": "Amazonas", "instituicoes": [
                { "sigla": "TRF1", "nome": "TRF 1ª Região", "dataUltimoEnvio": "03/12/2026" },
                { "sigla": "TJAM", "nome": "TJ do Amazonas", "dataUltimoEnvio": "invalida" },
                { "nome": "Sem sigla", "dataUltimoEnvio": "03/12/2026" }
            ]}
        ]);

        let statuses = parse_statuses(&body);
        let acronyms: Vec<&str> = statuses.iter().map(|s| s.acronym.as_str()).collect();
        assert_eq!(acronyms, ["CJF", "CNJ", "TJAM", "TRF1"]);
        assert_eq!(statuses[1].state, None);
        assert_eq!(statuses[1].last_sent_on, Some(date(2020, 7, 8)));
        assert_eq!(statuses[2].last_sent_on, None);
        assert_eq!(statuses[3].last_sent_on, Some(date(2026, 12, 3)), "latest date wins");
    }

    #[test]
    fn parses_brazilian_dates_only() {
        assert_eq!(parse_br_date("03/12/2026"), Some(date(2026, 12, 3)));
        assert_eq!(parse_br_date("2026-12-03"), None);
        assert_eq!(parse_br_date("31/02/2026"), None);
    }
}
