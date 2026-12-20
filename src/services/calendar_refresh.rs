//! Yearly court calendar coverage check and manager notification (#102).
//!
//! Inspects active courts used by each firm's open cases and deadlines (plus default courts TJSP, TRF3 and TRT2)
//! for `today.year() + 1`, checks `court_calendar_years` coverage and pending suggestions for that year, and sends
//! one idempotent in-app notification per `(firm_id, user_id, next_year)` to active members with
//! `law.calendar.manage`.

use std::collections::{BTreeSet, HashSet};

use laravel::db;
use laravel::time::civil::Date;

use crate::models::Firm;
use crate::models::calendar_entry::CALENDAR_MANAGE_PERMISSION;
use crate::models::court::{Court, CourtCalendarYear};
use crate::services::notifications::{NotificationCategory, NotifyPayload, notify_users};
use crate::support::deadlines::CourtRef;

pub const NEXT_YEAR_MISSING_KIND: &str = "calendar.next_year_missing";
pub const CALENDAR_SUGGESTIONS_URL: &str = "/erp/juridico/calendario/sugestoes";
const DEFAULT_COURT_CODES: [(i32, i32); 3] = [(8, 26), (4, 3), (5, 2)];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarRefreshReport {
    pub next_year: i16,
    pub firms_checked: usize,
    pub notifications_sent: u64,
}

/// Checks `today.year() + 1` calendar coverage for every firm and notifies calendar managers idempotently.
pub async fn check_next_year_calendar_coverage(today: Date) -> laravel::Result<CalendarRefreshReport> {
    let next_year = today.year() + 1;
    let courts = Court::all_ordered().await?;
    let covered = covered_court_ids(i32::from(next_year)).await?;
    let firms = Firm::query().order_by(Firm::id.asc()).get().await?;

    let mut report = CalendarRefreshReport {
        next_year,
        firms_checked: firms.len(),
        notifications_sent: 0,
    };
    for firm in &firms {
        report.notifications_sent += check_firm_coverage(firm.id, next_year, &courts, &covered).await?;
    }
    Ok(report)
}

async fn covered_court_ids(year: i32) -> laravel::Result<HashSet<i64>> {
    let rows = CourtCalendarYear::query()
        .filter(CourtCalendarYear::year.eq(year))
        .get()
        .await?;
    Ok(rows.into_iter().map(|r| r.court_id).collect())
}

async fn check_firm_coverage(
    firm_id: i64,
    next_year: i16,
    courts: &[Court],
    covered: &HashSet<i64>,
) -> laravel::Result<u64> {
    let active_codes = firm_active_court_codes(firm_id).await?;
    let missing: Vec<String> = courts
        .iter()
        .filter(|c| active_codes.contains(&(c.segment, c.tribunal_code)) && !covered.contains(&c.id))
        .map(|c| c.acronym.clone())
        .collect();
    let pending_count = pending_suggestions_for_year(firm_id, next_year).await?;
    if missing.is_empty() && pending_count == 0 {
        return Ok(0);
    }

    let recipients = calendar_managers(firm_id).await?;
    if recipients.is_empty() {
        return Ok(0);
    }

    let payload = NotifyPayload {
        firm_id,
        legal_case_id: None,
        category: NotificationCategory::CalendarProposal,
        kind: NEXT_YEAR_MISSING_KIND.to_string(),
        title: format!("Calendário forense de {next_year}: revisão anual necessária"),
        body: build_notification_body(next_year, &missing, pending_count),
        link_url: Some(CALENDAR_SUGGESTIONS_URL.to_string()),
        dedupe_key: Some(format!("{NEXT_YEAR_MISSING_KIND}:{next_year}")),
    };
    notify_users(&recipients, &payload).await
}

async fn firm_active_court_codes(firm_id: i64) -> laravel::Result<BTreeSet<(i32, i32)>> {
    let mut codes: BTreeSet<(i32, i32)> = DEFAULT_COURT_CODES.into_iter().collect();

    let deadline_refs = db::query!(
        "SELECT DISTINCT court_ref FROM deadlines
         WHERE firm_id = {firm_id} AND completed_at IS NULL AND cancelled_at IS NULL
           AND court_ref IS NOT NULL"
    )
    .select_as::<(String,)>()
    .await?;
    for (raw,) in deadline_refs {
        insert_court_code(&mut codes, &raw);
    }

    let case_numbers = db::query!(
        "SELECT DISTINCT case_number FROM legal_cases
         WHERE firm_id = {firm_id} AND status NOT IN ('encerrado', 'arquivado')
           AND case_number IS NOT NULL"
    )
    .select_as::<(String,)>()
    .await?;
    for (raw,) in case_numbers {
        insert_court_code(&mut codes, &raw);
    }

    Ok(codes)
}

fn insert_court_code(codes: &mut BTreeSet<(i32, i32)>, raw: &str) {
    let Some(parsed) = CourtRef::parse(raw) else {
        return;
    };
    if let (Some(segment), Some(tribunal)) = (parsed.segment, parsed.tribunal) {
        codes.insert((i32::from(segment), i32::from(tribunal)));
    }
}

async fn pending_suggestions_for_year(firm_id: i64, year: i16) -> laravel::Result<usize> {
    let year_start = Date::new(year, 1, 1)?;
    let year_end = Date::new(year, 12, 31)?;
    let (count,) = db::query!(
        "SELECT COUNT(*)
         FROM calendar_entries s
         WHERE s.is_current = true
           AND s.status = 'suggested'
           AND s.starts_on <= {year_end}
           AND s.ends_on >= {year_start}
           AND (
             s.firm_id = {firm_id}
             OR (
               s.firm_id IS NULL
               AND NOT EXISTS (
                 SELECT 1
                 FROM calendar_entries d
                 WHERE d.firm_id = {firm_id}
                   AND d.import_source = COALESCE(s.import_source, 'suggestion')
                   AND d.import_external_id = COALESCE(s.import_external_id, s.entry_key)
               )
             )
           )"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .next()
    .unwrap_or((0,));
    Ok(usize::try_from(count).unwrap_or(0))
}

async fn calendar_managers(firm_id: i64) -> laravel::Result<Vec<i64>> {
    let permission = CALENDAR_MANAGE_PERMISSION;
    let rows = db::query!(
        "SELECT DISTINCT fu.user_id
         FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id}
           AND fu.active = true
           AND fu.status = 'ativo'
           AND fu.removed_at IS NULL
           AND p.key = {permission}
         ORDER BY fu.user_id ASC"
    )
    .select_as::<(i64,)>()
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

fn build_notification_body(next_year: i16, missing_courts: &[String], pending_count: usize) -> String {
    let mut parts = Vec::new();
    if !missing_courts.is_empty() {
        parts.push(format!(
            "Tribunais sem calendário anual completo para {next_year}: {}.",
            missing_courts.join(", ")
        ));
    }
    if pending_count > 0 {
        parts.push(format!(
            "Há {pending_count} sugestão(ões) pendente(s) para {next_year} aguardando revisão."
        ));
    }
    parts.push(format!(
        "Checklist anual ({next_year}): confira os atos oficiais dos tribunais, confirme a Portaria DFORSP (JFSP) e revise as sugestões importadas do TJSP."
    ));
    parts.join(" ")
}
