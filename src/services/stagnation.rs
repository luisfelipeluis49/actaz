//! Stagnation alerts (#31): what counts as movement of a case, and the daily sweep that opens and resolves
//! alerts. Behaviour spec: `docs/domain/stagnation-alerts.md`.

use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Timestamp, Unit, civil};
use serde_json::json;

use crate::models::stagnation_alert::{ACTIVITY_PREFIX, STATUS_DISMISSED, STATUS_OPEN, STATUS_RESOLVED, SUBJECT_TYPE};
use crate::models::stagnation_rule::Thresholds;
use crate::models::{Firm, LegalCase, StagnationAlert, record_activity};

pub const TIMEZONE: &str = "America/Sao_Paulo";
const ACTIVE_STATUS: &str = "active";
/// `activity_log.subject_type` of rows about a case (`legal_case.created`, `legal_case.updated`, ...).
const CASE_SUBJECT_TYPE: &str = "LegalCase";

/// Why the job resolved an open alert (stored in the activity log).
pub const RESOLVED_BY_MOVEMENT: &str = "movement";
pub const RESOLVED_NOT_STAGNANT: &str = "no_longer_stagnant";

#[derive(db::FromRow)]
struct MovementRow {
    legal_case_id: i64,
    last_at: Option<Timestamp>,
    last_publication_on: Option<civil::Date>,
}

/// # Movement of a case: the one definition (#31)
///
/// The last movement of a case is the latest America/Sao_Paulo date among:
///
/// - a publication linked to the case: its `availability_date`;
/// - a deadline: created, or completed (`completed_at`);
/// - a task or an appointment linked to the case: created, or completed (task `completed_at`; an appointment
///   has no completion flag, so it counts once it has ended, `ends_at`);
/// - a hearing: created, updated, or held (`starts_at` of a hearing with status `held`);
/// - an expert examination: created, updated, or held (`examination_at`);
/// - any `activity_log` row about the case (`subject_type = 'LegalCase'` with its id, or `metadata.legal_case_id`),
///   except this module's own `stagnation_alert.*` rows;
/// - and, as a floor, the case's own `created_at`, so a case with nothing else still has a date.
///
/// Moments after `now` (a future hearing or appointment) are ignored. Timestamps are stored in UTC and turned
/// into São Paulo dates here, so 01:30Z on day D counts as day D-1.
///
/// Returns every case of the firm (any status), keyed by case id. No user filter: callers that show the result
/// to a user must go through the sealed-case helpers.
pub async fn last_movements(firm_id: i64, now: Timestamp) -> laravel::Result<HashMap<i64, civil::Date>> {
    movements(firm_id, None, now).await
}

/// [`last_movements`] for one case of the firm (`None` when the case is not in the firm).
pub async fn last_movement_on(
    firm_id: i64,
    legal_case_id: i64,
    now: Timestamp,
) -> laravel::Result<Option<civil::Date>> {
    Ok(movements(firm_id, Some(legal_case_id), now)
        .await?
        .remove(&legal_case_id))
}

async fn movements(firm_id: i64, case_id: Option<i64>, now: Timestamp) -> laravel::Result<HashMap<i64, civil::Date>> {
    let today = sao_paulo_date(now)?;
    let excluded = format!("{ACTIVITY_PREFIX}%");
    let case_type = CASE_SUBJECT_TYPE;

    // TODO(#91): once `deadlines.cancelled_at` exists, cancelling counts as movement: replace the TODO(#91) SQL
    // comment below with `UNION ALL SELECT legal_case_id, cancelled_at FROM deadlines WHERE firm_id = {firm_id}`.
    let rows = db::query!(
        "WITH moments AS (
            SELECT id AS legal_case_id, created_at AS at FROM legal_cases WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, created_at FROM deadlines WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, completed_at FROM deadlines WHERE firm_id = {firm_id}
            -- TODO(#91): deadline cancellations (cancelled_at), see the Rust comment above
            UNION ALL SELECT legal_case_id, created_at FROM tasks WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, completed_at FROM tasks WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, created_at FROM appointments WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, ends_at FROM appointments WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, created_at FROM hearings WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, updated_at FROM hearings WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, starts_at FROM hearings WHERE firm_id = {firm_id} AND status = 'held'
            UNION ALL SELECT legal_case_id, created_at FROM expert_examinations WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, updated_at FROM expert_examinations WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, examination_at FROM expert_examinations WHERE firm_id = {firm_id}
            UNION ALL SELECT
                CASE WHEN subject_type = {case_type} THEN subject_id
                     ELSE (metadata->>'legal_case_id')::bigint END,
                created_at
            FROM activity_log
            WHERE firm_id = {firm_id}
              AND action NOT LIKE {excluded}
              AND ((subject_type = {case_type} AND subject_id IS NOT NULL)
                   OR json_typeof(metadata->'legal_case_id') = 'number')
        ),
        latest AS (
            SELECT legal_case_id, MAX(at) AS last_at FROM moments
            WHERE legal_case_id IS NOT NULL AND at IS NOT NULL AND at <= {now}
            GROUP BY legal_case_id
        ),
        published AS (
            SELECT legal_case_id, MAX(availability_date) AS last_publication_on FROM publications
            WHERE firm_id = {firm_id} AND legal_case_id IS NOT NULL AND availability_date <= {today}
            GROUP BY legal_case_id
        )
        SELECT c.id AS legal_case_id, latest.last_at, published.last_publication_on
        FROM legal_cases c
        LEFT JOIN latest ON latest.legal_case_id = c.id
        LEFT JOIN published ON published.legal_case_id = c.id
        WHERE c.firm_id = {firm_id} AND ({case_id}::bigint IS NULL OR c.id = {case_id})"
    )
    .select_as::<MovementRow>()
    .await?;

    let mut result = HashMap::with_capacity(rows.len());
    for row in rows {
        let from_timestamps = row.last_at.map(sao_paulo_date).transpose()?;
        if let Some(date) = from_timestamps.max(row.last_publication_on) {
            result.insert(row.legal_case_id, date);
        }
    }
    Ok(result)
}

pub fn sao_paulo_date(at: Timestamp) -> laravel::Result<civil::Date> {
    Ok(at.in_tz(TIMEZONE)?.date())
}

/// What one sweep did, for logs and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub opened: u32,
    pub refreshed: u32,
    pub resolved: u32,
    pub suppressed: u32,
}

/// The daily job (#31): for every firm, resolves open alerts whose case moved (or no longer qualifies), refreshes
/// the others, and opens one alert per active case without movement for at least its threshold. Idempotent:
/// running it twice on the same day changes nothing. Never touches the case or its deadlines.
pub async fn sweep(now: Timestamp) -> laravel::Result<SweepReport> {
    let mut report = SweepReport::default();
    for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
        sweep_firm(firm.id, now, &mut report).await?;
    }
    Ok(report)
}

/// [`sweep`] for one firm.
pub async fn sweep_firm(firm_id: i64, now: Timestamp, report: &mut SweepReport) -> laravel::Result<()> {
    let thresholds = Thresholds::for_firm(firm_id).await?;
    let open_alerts = StagnationAlert::query()
        .filter(StagnationAlert::firm_id.eq(firm_id) & StagnationAlert::status.eq(STATUS_OPEN))
        .get()
        .await?;
    if thresholds.is_empty() && open_alerts.is_empty() {
        return Ok(());
    }

    let today = sao_paulo_date(now)?;
    let movements = last_movements(firm_id, now).await?;
    let cases: HashMap<i64, LegalCase> = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::status.eq(ACTIVE_STATUS))
        .get()
        .await?
        .into_iter()
        .map(|c| (c.id, c))
        .collect();

    let mut still_open = Vec::new();
    for mut alert in open_alerts {
        let case = cases.get(&alert.legal_case_id);
        let last = movements.get(&alert.legal_case_id).copied();
        let assessment = case.and_then(|c| assess(c, last, &thresholds, today));
        let moved = last.is_some_and(|date| date > alert.last_movement_on);

        match assessment {
            Some(stagnant) if !moved => {
                let responsible = case.and_then(|c| c.responsible_user_id);
                if alert.days_without_movement != stagnant.days
                    || alert.threshold_days != stagnant.threshold
                    || alert.responsible_user_id != responsible
                {
                    update!(alert {
                        days_without_movement: stagnant.days,
                        threshold_days: stagnant.threshold,
                        responsible_user_id: responsible,
                    })
                    .await?;
                    report.refreshed += 1;
                }
                still_open.push(alert.legal_case_id);
            }
            _ => {
                let reason = if moved {
                    RESOLVED_BY_MOVEMENT
                } else {
                    RESOLVED_NOT_STAGNANT
                };
                resolve(&mut alert, reason, now).await?;
                report.resolved += 1;
            }
        }
    }

    let mut latest_dismissed: HashMap<i64, StagnationAlert> = HashMap::new();
    for alert in StagnationAlert::query()
        .filter(StagnationAlert::firm_id.eq(firm_id) & StagnationAlert::status.eq(STATUS_DISMISSED))
        .order_by(StagnationAlert::id.asc())
        .get()
        .await?
    {
        latest_dismissed.insert(alert.legal_case_id, alert);
    }

    let mut ordered: Vec<&LegalCase> = cases.values().collect();
    ordered.sort_by_key(|c| c.id);
    for case in ordered {
        if still_open.contains(&case.id) {
            continue;
        }
        let last = movements.get(&case.id).copied();
        let Some(stagnant) = assess(case, last, &thresholds, today) else {
            continue;
        };
        if latest_dismissed
            .get(&case.id)
            .is_some_and(|dismissed| dismissed.suppresses(stagnant.last_movement_on, today))
        {
            report.suppressed += 1;
            continue;
        }
        open(case, stagnant).await?;
        report.opened += 1;
    }

    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Stagnant {
    last_movement_on: civil::Date,
    days: i32,
    threshold: i32,
}

/// `Some` when the active case has gone at least its threshold in days without movement (`days >= threshold`).
fn assess(
    case: &LegalCase,
    last: Option<civil::Date>,
    thresholds: &Thresholds,
    today: civil::Date,
) -> Option<Stagnant> {
    if case.status != ACTIVE_STATUS {
        return None;
    }
    let threshold = thresholds.for_area(case.practice_area.as_deref())?;
    let last_movement_on = last?;
    let days = i32::try_from(days_between(last_movement_on, today)).ok()?;
    (days >= threshold).then_some(Stagnant {
        last_movement_on,
        days,
        threshold,
    })
}

/// Whole calendar days from `from` to `to` (negative when `to` is earlier).
pub fn days_between(from: civil::Date, to: civil::Date) -> i64 {
    from.until((Unit::Day, to))
        .map(|span| i64::from(span.get_days()))
        .unwrap_or(0)
}

async fn open(case: &LegalCase, stagnant: Stagnant) -> laravel::Result<StagnationAlert> {
    let alert = create!(StagnationAlert {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: case.responsible_user_id,
        last_movement_on: stagnant.last_movement_on,
        days_without_movement: stagnant.days,
        threshold_days: stagnant.threshold,
        status: STATUS_OPEN,
    })
    .await?;

    record_activity(
        Some(alert.firm_id),
        None,
        "stagnation_alert.opened",
        Some(SUBJECT_TYPE),
        Some(alert.id),
        json!({
            "legal_case_id": alert.legal_case_id,
            "last_movement_on": alert.last_movement_on,
            "days_without_movement": alert.days_without_movement,
            "threshold_days": alert.threshold_days,
        }),
    )
    .await?;

    Ok(alert)
}

async fn resolve(alert: &mut StagnationAlert, reason: &str, now: Timestamp) -> laravel::Result<()> {
    update!(alert {
        status: STATUS_RESOLVED,
        resolved_at: Some(now),
    })
    .await?;

    record_activity(
        Some(alert.firm_id),
        None,
        "stagnation_alert.resolved",
        Some(SUBJECT_TYPE),
        Some(alert.id),
        json!({ "legal_case_id": alert.legal_case_id, "reason": reason }),
    )
    .await?;

    Ok(())
}
