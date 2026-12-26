//! The daily sweep (#70, ADR 0073): for every active monitor of this provider that was not checked in the last 20
//! hours, fetch the movements, upsert the new ones and tell the people who may see the case.
//!
//! - Rate limited: one fetch at a time through [`ProviderLimiter`]; the first HTTP 429 ends the run (the monitors not
//!   reached are the oldest-checked ones next time).
//! - Idempotent: movements are `INSERT … ON CONFLICT DO NOTHING` on `(firm_id, source, source_movement_id)`; only the
//!   rows that were actually inserted count as new and notify, so a retry or a second worker sends nothing twice.
//! - The first check of a monitor imports the history as `lida` (a baseline) and sends no notification; only
//!   movements discovered later are `nova`.
//! - Sealed cases are skipped unless an Administrator has explicitly opted the case in (#204, ADR 0073 amendment):
//!   without opt-in, their CNJ number is never sent to the provider.
//! - Logs counts only. Movement text, CNJ numbers and provider answers never reach logs or error reports.

use laravel::db::{self, FromRow, query};

use super::{
    MovementQuery, NOTIFICATION_KIND, ProcessDataSource, ProviderLimiter, REASON_INVALID_CNJ, REASON_UNREADABLE_CNJ,
    RawMovement, SourceError,
};
use crate::models::LegalCase;
use crate::support::blind_index::movement_digest;
use crate::support::lenient_encrypted::LenientEncrypted;

/// Monitors checked in one run; the rest wait for the next run.
pub const MAX_PER_RUN: i64 = 300;
/// Movements read from one answer, and the length kept of each text.
pub const MAX_MOVEMENTS_PER_FETCH: usize = 500;
pub const MAX_DESCRIPTION_CHARS: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub checked: u32,
    pub failed: u32,
    pub new_movements: u32,
    pub notified: u32,
    pub rate_limited: bool,
}

#[derive(FromRow)]
struct DueMonitor {
    firm_id: i64,
    id: i64,
    legal_case_id: i64,
    cnj_number_encrypted: LenientEncrypted<String>,
    tribunal: String,
}

pub async fn sweep(source: &dyn ProcessDataSource, limiter: &ProviderLimiter) -> laravel::Result<SweepReport> {
    let key = source.key();
    let due = due_monitors(key).await?;

    let mut report = SweepReport::default();
    for monitor in due {
        let digits = match cnj_digits(&monitor) {
            Ok(digits) => digits,
            Err(reason) => {
                record_failure(&monitor, reason).await?;
                report.checked += 1;
                report.failed += 1;
                continue;
            }
        };
        let request = MovementQuery {
            cnj_digits: digits,
            tribunal: monitor.tribunal.clone(),
        };
        limiter.acquire().await;
        report.checked += 1;
        if fetch_and_record(source, limiter, key, &monitor, &request, &mut report).await? {
            break;
        }
    }
    Ok(report)
}

async fn due_monitors(key: &str) -> laravel::Result<Vec<DueMonitor>> {
    query!(
        "SELECT firm_id, id, legal_case_id, cnj_number_encrypted, tribunal
            FROM process_monitors
            WHERE active AND provider = {key}
                AND NOT EXISTS (
                    SELECT 1 FROM legal_cases AS c
                    WHERE c.firm_id = process_monitors.firm_id
                        AND c.id = process_monitors.legal_case_id
                        AND c.is_sealed
                        AND NOT c.sealed_monitoring_opted_in
                )
                AND (last_checked_at IS NULL OR last_checked_at <= now() - interval '20 hours')
            ORDER BY last_checked_at ASC NULLS FIRST, id ASC
            LIMIT {MAX_PER_RUN}"
    )
    .select_as::<DueMonitor>()
    .await
}

/// Fetches one monitor's movements and records the answer. Returns `true` when the provider rate-limited the run.
async fn fetch_and_record(
    source: &dyn ProcessDataSource,
    limiter: &ProviderLimiter,
    key: &'static str,
    monitor: &DueMonitor,
    request: &MovementQuery,
    report: &mut SweepReport,
) -> laravel::Result<bool> {
    match source.fetch(request).await {
        Ok(movements) => {
            let (new, notified) = Box::pin(record_success(monitor, key, movements)).await?;
            report.new_movements += new;
            report.notified += notified;
            Ok(false)
        }
        Err(SourceError { reason, .. }) => {
            record_failure(monitor, reason).await?;
            report.failed += 1;
            if reason != super::REASON_RATE_LIMITED {
                return Ok(false);
            }
            limiter.pause().await;
            report.rate_limited = true;
            Ok(true)
        }
    }
}

/// The 20 digits of the number, or the reason why the provider is not asked.
fn cnj_digits(monitor: &DueMonitor) -> Result<String, &'static str> {
    let number = monitor
        .cnj_number_encrypted
        .read("process_monitors", monitor.id)
        .map_err(|_| REASON_UNREADABLE_CNJ)?;
    let digits: String = number
        .map(String::as_str)
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    if digits.len() == 20 {
        Ok(digits)
    } else {
        Err(REASON_INVALID_CNJ)
    }
}

async fn record_failure(monitor: &DueMonitor, reason: &'static str) -> laravel::Result<()> {
    let (firm_id, id) = (monitor.firm_id, monitor.id);
    query!(
        "UPDATE process_monitors
            SET last_checked_at = now(), last_error = {reason}, consecutive_failures = consecutive_failures + 1,
                updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id} AND active"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(FromRow)]
struct LockedCaseState {
    is_sealed: bool,
    sealed_monitoring_opted_in: bool,
}

#[derive(FromRow)]
struct LockedForSync {
    legal_case_id: i64,
    created_by_user_id: Option<i64>,
    active: bool,
    first_sync: bool,
}

fn canonical(movement: &RawMovement) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        movement.source_movement_id,
        movement.occurred_unix,
        movement.code.as_deref().unwrap_or_default(),
        movement.description
    )
}

fn truncated(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Stores one answer in one transaction. Returns `(new movements, notifications)`.
async fn record_success(
    monitor: &DueMonitor,
    source_key: &'static str,
    movements: Vec<RawMovement>,
) -> laravel::Result<(u32, u32)> {
    let (firm_id, id, case_id) = (monitor.firm_id, monitor.id, monitor.legal_case_id);
    db::transaction(async |_| {
        // Lock `legal_cases` before `process_monitors` (matching `revoke_sealed_opt_in` to avoid deadlocks).
        // If the case was deleted, sealed without opt-in, or had its opt-in revoked mid-fetch, drop the answer.
        if !case_allows_sync(firm_id, case_id).await? {
            return Ok((0, 0));
        }
        let locked = lock_monitor_for_sync(firm_id, id).await?;
        // Switched off (or removed) while the provider was answering: the answer is dropped.
        let Some(locked) = locked.filter(|row| row.active) else {
            return Ok((0, 0));
        };
        let status = if locked.first_sync { "lida" } else { "nova" };
        let new_count = insert_movements(firm_id, id, source_key, status, &movements).await?;
        mark_monitor_checked(firm_id, id).await?;
        let mut notified = 0_u32;
        if new_count > 0 && !locked.first_sync {
            notified = notify_team(firm_id, locked.legal_case_id, locked.created_by_user_id, new_count).await?;
        }
        Ok((new_count, notified))
    })
    .await
}

async fn case_allows_sync(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let state = query!(
        "SELECT is_sealed, sealed_monitoring_opted_in FROM legal_cases
            WHERE firm_id = {firm_id} AND id = {case_id} FOR UPDATE"
    )
    .select_as::<LockedCaseState>()
    .await?
    .into_iter()
    .next();
    Ok(matches!(state, Some(s) if !s.is_sealed || s.sealed_monitoring_opted_in))
}

async fn lock_monitor_for_sync(firm_id: i64, id: i64) -> laravel::Result<Option<LockedForSync>> {
    Ok(query!(
        "SELECT legal_case_id, created_by_user_id, active, (last_checked_at IS NULL) AS first_sync
            FROM process_monitors WHERE firm_id = {firm_id} AND id = {id} FOR UPDATE"
    )
    .select_as::<LockedForSync>()
    .await?
    .into_iter()
    .next())
}

async fn mark_monitor_checked(firm_id: i64, id: i64) -> laravel::Result<()> {
    query!(
        "UPDATE process_monitors
            SET last_checked_at = now(), last_error = NULL, consecutive_failures = 0, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Inserts the answer's usable movements (the first `MAX_MOVEMENTS_PER_FETCH`). Returns how many were new.
async fn insert_movements(
    firm_id: i64,
    id: i64,
    source_key: &'static str,
    status: &'static str,
    movements: &[RawMovement],
) -> laravel::Result<u32> {
    let mut new_count = 0_u32;
    for movement in movements.iter().take(MAX_MOVEMENTS_PER_FETCH) {
        let source_id = movement.source_movement_id.trim();
        if source_id.is_empty() || source_id.chars().count() > 160 || movement.description.trim().is_empty() {
            continue;
        }
        let sealed = laravel::crypt::encrypt_string(&truncated(&movement.description, MAX_DESCRIPTION_CHARS))?;
        let digest = movement_digest(firm_id, &canonical(movement))?;
        let code = movement
            .code
            .as_deref()
            .map(|code| truncated(code.trim(), 40))
            .filter(|code| !code.is_empty());
        let occurred = movement.occurred_unix as f64;
        let inserted = query!(
            "INSERT INTO process_movements
                (firm_id, monitor_id, source, source_movement_id, occurred_at, code, description_encrypted,
                 raw_sha256, status)
                VALUES ({firm_id}, {id}, {source_key}, {source_id}, to_timestamp({occurred}::double precision),
                        {code}, {sealed}, {digest}, {status})
                ON CONFLICT (firm_id, source, source_movement_id) DO NOTHING
                RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if inserted.is_some() {
            new_count += 1;
        }
    }
    Ok(new_count)
}

/// Tells the case's team about new movements (never the case title, number or text). Returns how many were told.
async fn notify_team(firm_id: i64, case_id: i64, enabled_by: Option<i64>, new_count: u32) -> laravel::Result<u32> {
    // Never the case title, the number or the movement text: the page, behind the case's visibility rules, has them.
    let title = "Novos andamentos em processo monitorado";
    let body = format!("{new_count} andamento(s) aguardam triagem. Nenhum prazo é criado automaticamente.");
    let link = format!("/erp/juridico/cases/{case_id}");
    let mut notified = 0_u32;
    for user_id in recipients_for(firm_id, case_id, enabled_by).await? {
        query!(
            "INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url)
                VALUES ({firm_id}, {user_id}, {NOTIFICATION_KIND}, {title}, {body}, {link})"
        )
        .statement()
        .await?;
        notified += 1;
    }
    Ok(notified)
}

/// The case's responsible lawyer and team (plus the member who enabled the monitor), each an active member who may
/// see the case. A member who cannot see it (sealed or strict allow-list, confidentiality) is never notified.
async fn recipients_for(firm_id: i64, case_id: i64, enabled_by: Option<i64>) -> laravel::Result<Vec<i64>> {
    let team = query!(
        "SELECT user_id FROM case_members WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
         UNION
         SELECT responsible_user_id FROM legal_cases
            WHERE firm_id = {firm_id} AND id = {case_id} AND responsible_user_id IS NOT NULL"
    )
    .select_as::<(i64,)>()
    .await?;
    let mut candidates: Vec<i64> = team.into_iter().map(|(user_id,)| user_id).collect();
    candidates.extend(enabled_by);
    candidates.sort_unstable();
    candidates.dedup();

    let mut users = Vec::new();
    for user_id in candidates {
        let active = query!(
            "SELECT 1 FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}
                AND active AND status = 'ativo' AND removed_at IS NULL"
        )
        .scalar::<i32>()
        .await?
        .is_some();
        if !active {
            continue;
        }
        let visible = LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::disclosure_visibility(user_id, firm_id))
            .exists()
            .await?;
        if visible {
            users.push(user_id);
        }
    }
    Ok(users)
}
