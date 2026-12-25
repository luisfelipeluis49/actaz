//! Stagnation alerts (#31): what counts as movement of a case, and the daily sweep that opens and resolves
//! alerts. Behaviour spec: `docs/domain/stagnation-alerts.md`.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Timestamp, Unit, civil};
use serde_json::json;

use crate::models::stagnation_alert::{
    ACTIVITY_PREFIX, KIND_THRESHOLD, STATUS_DISMISSED, STATUS_OPEN, STATUS_RESOLVED, SUBJECT_TYPE,
};
use crate::models::stagnation_rule::Thresholds;
use crate::models::{Firm, LegalCase, StagnationAlert, record_activity};
use crate::services::member_handover::{HANDED_OVER, RESPONSIBLE_CHANGED};
use crate::services::stall_periods;

pub const TIMEZONE: &str = "America/Sao_Paulo";
const ACTIVE_STATUS: &str = "active";
/// `activity_log.subject_type` of rows about a case (`legal_case.created`, `legal_case.updated`, ...).
const CASE_SUBJECT_TYPE: &str = "LegalCase";

/// Logged when the statutory stall periods of a case (#106) change. Excluded from the movement definition below: recording a
/// milestone or a pending act is bookkeeping, not movement of the case, and must not reset the Art. 485 II count.
pub const STALL_PERIODS_UPDATED_ACTION: &str = "legal_case.stall_periods_updated";

/// Why the job resolved an open alert (stored in the activity log).
pub const RESOLVED_BY_MOVEMENT: &str = "movement";
pub const RESOLVED_NOT_STAGNANT: &str = "no_longer_stagnant";

#[derive(db::FromRow)]
struct MovementRow {
    legal_case_id: i64,
    last_at: Option<Timestamp>,
    last_publication_on: Option<civil::Date>,
}

/// The firm's alerts on cases this user may see (sealed-case helpers, #28).
pub fn visible_alerts(user_id: i64, firm_id: i64) -> laravel::db::Builder<StagnationAlert> {
    StagnationAlert::query().filter(
        StagnationAlert::firm_id.eq(firm_id)
            & StagnationAlert::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)),
    )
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
///   except this module's own `stagnation_alert.*` rows and the hand-over of a member who leaves (#519);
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
    let rows = movement_rows(firm_id, case_id, (now, today)).await?;
    let mut result = HashMap::with_capacity(rows.len());
    for row in rows {
        let from_timestamps = row.last_at.map(sao_paulo_date).transpose()?;
        if let Some(date) = from_timestamps.max(row.last_publication_on) {
            result.insert(row.legal_case_id, date);
        }
    }
    Ok(result)
}

/// Recording a milestone or a pending act (#106) or checking for conflicts (#519) is bookkeeping, not movement. A deadline cancelled after a
/// publication review (#91) counts as movement too.
async fn movement_rows(
    firm_id: i64,
    case_id: Option<i64>,
    (now, today): (Timestamp, civil::Date),
) -> laravel::Result<Vec<MovementRow>> {
    let excluded = format!("{ACTIVITY_PREFIX}%");
    let settings_action = STALL_PERIODS_UPDATED_ACTION;
    let handed_over = format!("%.{HANDED_OVER}");
    db::query!(
        "WITH moments AS (
            SELECT id AS legal_case_id, created_at AS at FROM legal_cases WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, created_at FROM deadlines WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, completed_at FROM deadlines WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, cancelled_at FROM deadlines WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, created_at FROM tasks WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, completed_at FROM tasks WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, created_at FROM appointments WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, ends_at FROM appointments WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, created_at FROM hearings WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, updated_at FROM hearings WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, starts_at FROM hearings WHERE firm_id = {firm_id} AND status = 'held' UNION ALL SELECT legal_case_id, created_at FROM expert_examinations WHERE firm_id = {firm_id} UNION ALL SELECT legal_case_id, updated_at FROM expert_examinations WHERE firm_id = {firm_id}
            UNION ALL SELECT legal_case_id, examination_at FROM expert_examinations WHERE firm_id = {firm_id} UNION ALL SELECT
                CASE WHEN subject_type = {CASE_SUBJECT_TYPE} THEN subject_id
                     ELSE (metadata->>'legal_case_id')::bigint END,
                created_at
            FROM activity_log
            WHERE firm_id = {firm_id}
              AND action NOT LIKE {excluded} AND action NOT LIKE 'legal_case.conflict_%'
              AND action <> {settings_action} AND action NOT LIKE {handed_over} AND (action <> {RESPONSIBLE_CHANGED} OR metadata->'member_removed' IS NULL)
              AND ((subject_type = {CASE_SUBJECT_TYPE} AND subject_id IS NOT NULL)
                   OR json_typeof(metadata->'legal_case_id') = 'number')
        ),
        latest AS (
            SELECT legal_case_id, MAX(at) AS last_at FROM moments
            WHERE legal_case_id IS NOT NULL AND at IS NOT NULL AND at <= {now} GROUP BY legal_case_id
        ), published AS (
            SELECT legal_case_id, MAX(availability_date) AS last_publication_on FROM publications
            WHERE firm_id = {firm_id} AND legal_case_id IS NOT NULL AND availability_date <= {today} GROUP BY legal_case_id
        )
        SELECT c.id AS legal_case_id, latest.last_at, published.last_publication_on
        FROM legal_cases c
        LEFT JOIN latest ON latest.legal_case_id = c.id LEFT JOIN published ON published.legal_case_id = c.id
        WHERE c.firm_id = {firm_id} AND ({case_id}::bigint IS NULL OR c.id = {case_id})"
    )
    .select_as::<MovementRow>()
    .await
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

/// The daily job (#31, #106): for every firm, resolves open alerts whose case moved (or no longer qualifies),
/// refreshes the others, and opens the alerts a case should have: one for the firm's own threshold (#31) and one per
/// statutory stall period (#106, `services::stall_periods`). Idempotent: running it twice on the same day changes
/// nothing. Never touches the case, its status or its deadlines.
pub async fn sweep(now: Timestamp) -> laravel::Result<SweepReport> {
    let mut report = SweepReport::default();
    for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
        sweep_firm(firm.id, now, &mut report).await?;
    }
    Ok(report)
}

/// Case statuses the sweep looks at. Enforcement periods keep running while a case is suspended or archived
/// (`services::stall_periods`); the #31 threshold and Art. 485 only look at active cases.
const SWEPT_STATUSES: &[&str] = &["active", "suspended", "archived"];

/// [`sweep`] for one firm.
pub async fn sweep_firm(firm_id: i64, now: Timestamp, report: &mut SweepReport) -> laravel::Result<()> {
    let thresholds = Thresholds::for_firm(firm_id).await?;
    let open_alerts = StagnationAlert::query()
        .filter(StagnationAlert::firm_id.eq(firm_id) & StagnationAlert::status.eq(STATUS_OPEN))
        .get()
        .await?;

    let today = sao_paulo_date(now)?;
    let movements = last_movements(firm_id, now).await?;
    let cases: HashMap<i64, LegalCase> = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::status.is_in(SWEPT_STATUSES.iter().copied()))
        .get()
        .await?
        .into_iter()
        .map(|c| (c.id, c))
        .collect();

    let wanted = wanted_alerts(&cases, &movements, &thresholds, today);
    let state = SweepState {
        cases: &cases,
        movements: &movements,
        wanted: &wanted,
        now,
    };
    let mut still_open: HashSet<(i64, String)> = HashSet::new();
    for alert in open_alerts {
        if let Some(key) = reconcile_alert(alert, &state, report).await? {
            still_open.insert(key);
        }
    }
    open_missing_alerts(firm_id, &state, &still_open, today, report).await
}

/// What the sweep compares the stored alerts against.
struct SweepState<'a> {
    cases: &'a HashMap<i64, LegalCase>,
    movements: &'a HashMap<i64, civil::Date>,
    wanted: &'a HashMap<(i64, String), Wanted>,
    now: Timestamp,
}

/// What every case should have today, keyed by (case, kind).
fn wanted_alerts(
    cases: &HashMap<i64, LegalCase>,
    movements: &HashMap<i64, civil::Date>,
    thresholds: &Thresholds,
    today: civil::Date,
) -> HashMap<(i64, String), Wanted> {
    let mut wanted: HashMap<(i64, String), Wanted> = HashMap::new();
    for case in cases.values() {
        let last = movements.get(&case.id).copied();
        if let Some(stagnant) = assess(case, last, thresholds, today) {
            wanted.insert((case.id, KIND_THRESHOLD.to_string()), Wanted::threshold(stagnant));
        }
        for alert in stall_periods::statutory_alerts(&facts_of(case), last, today) {
            wanted.insert((case.id, alert.kind.to_string()), Wanted::statutory(alert));
        }
    }
    wanted
}

/// Refreshes an open alert that still stands, or resolves it. Returns its key when it stays open.
async fn reconcile_alert(
    mut alert: StagnationAlert,
    state: &SweepState<'_>,
    report: &mut SweepReport,
) -> laravel::Result<Option<(i64, String)>> {
    let key = (alert.legal_case_id, alert.kind.clone());
    let responsible = state
        .cases
        .get(&alert.legal_case_id)
        .and_then(|c| c.responsible_user_id);
    match state.wanted.get(&key) {
        Some(want) if want.same_alert(&alert) => {
            if refresh_alert(&mut alert, want, responsible).await? {
                report.refreshed += 1;
            }
            Ok(Some(key))
        }
        want => {
            let reason = resolution_reason(want, &alert, state.movements);
            resolve(&mut alert, reason, state.now).await?;
            report.resolved += 1;
            Ok(None)
        }
    }
}

/// Writes the new counts when they changed; returns whether it did.
async fn refresh_alert(alert: &mut StagnationAlert, want: &Wanted, responsible: Option<i64>) -> laravel::Result<bool> {
    let days = clamp_days(want.days);
    let threshold = clamp_days(want.threshold);
    if alert.days_without_movement == days
        && alert.threshold_days == threshold
        && alert.responsible_user_id == responsible
        && alert.legal_date == want.legal_date
    {
        return Ok(false);
    }
    update!(alert {
        days_without_movement: days,
        threshold_days: threshold,
        responsible_user_id: responsible,
        legal_date: want.legal_date,
    })
    .await?;
    Ok(true)
}

fn resolution_reason(
    want: Option<&Wanted>,
    alert: &StagnationAlert,
    movements: &HashMap<i64, civil::Date>,
) -> &'static str {
    let moved = movements
        .get(&alert.legal_case_id)
        .is_some_and(|date| *date > alert.last_movement_on);
    match want {
        Some(want) if want.reference_on > alert.last_movement_on && counts_movement(&alert.kind) => {
            RESOLVED_BY_MOVEMENT
        }
        Some(want) if want.reference_on != alert.last_movement_on => RESOLVED_NOT_STAGNANT,
        Some(_) => RESOLVED_NEXT_STAGE,
        None if moved && counts_movement(&alert.kind) => RESOLVED_BY_MOVEMENT,
        None => RESOLVED_NOT_STAGNANT,
    }
}

/// Opens the wanted alerts that are not open yet, unless a dismissal still silences them.
async fn open_missing_alerts(
    firm_id: i64,
    state: &SweepState<'_>,
    still_open: &HashSet<(i64, String)>,
    today: civil::Date,
    report: &mut SweepReport,
) -> laravel::Result<()> {
    let mut latest_dismissed: HashMap<(i64, String), StagnationAlert> = HashMap::new();
    for alert in StagnationAlert::query()
        .filter(StagnationAlert::firm_id.eq(firm_id) & StagnationAlert::status.eq(STATUS_DISMISSED))
        .order_by(StagnationAlert::id.asc())
        .get()
        .await?
    {
        latest_dismissed.insert((alert.legal_case_id, alert.kind.clone()), alert);
    }

    let mut ordered: Vec<(&(i64, String), &Wanted)> = state.wanted.iter().collect();
    ordered.sort_by(|a, b| a.0.cmp(b.0));
    for (key, want) in ordered {
        if still_open.contains(key) {
            continue;
        }
        if latest_dismissed
            .get(key)
            .is_some_and(|dismissed| dismissed.suppresses_stage(want.stage.as_deref(), want.reference_on, today))
        {
            report.suppressed += 1;
            continue;
        }
        let Some(case) = state.cases.get(&key.0) else { continue };
        open(case, &key.1, want).await?;
        report.opened += 1;
    }

    Ok(())
}

/// Why the job resolved an alert of a statutory period that moved on to its next step (300 → 365 days, ...). The
/// next step opens as a new alert, so a dismissal only ever silences one step.
pub const RESOLVED_NEXT_STAGE: &str = "next_stage";

/// Whether movement of the case ends alerts of this kind. The enforcement periods (CPC Art. 921; Lei 6.830/1980
/// Art. 40) run from a fixed milestone, and movement in the case does not stop them; Art. 485 III ends when the
/// lawyer clears the pending act.
fn counts_movement(kind: &str) -> bool {
    kind == KIND_THRESHOLD || kind == stall_periods::KIND_STALLED_YEAR
}

/// The case facts the statutory rules read (dates and enums only, never sealed text).
pub fn facts_of(case: &LegalCase) -> stall_periods::CaseFacts<'_> {
    stall_periods::CaseFacts {
        status: &case.status,
        judicial: case.is_judicial(),
        phase: case.phase.as_deref(),
        enforcement_kind: case.enforcement_kind.as_deref(),
        opened_on: case.opened_on,
        unsuccessful_attempt_known_on: case.unsuccessful_attempt_known_on,
        prescription_years: case.prescription_years,
        plaintiff_pending_since: case.plaintiff_pending_since,
    }
}

fn clamp_days(days: i64) -> i32 {
    i32::try_from(days).unwrap_or(i32::MAX)
}

/// An alert a case should have today.
#[derive(Clone, Debug)]
struct Wanted {
    stage: Option<String>,
    reference_on: civil::Date,
    days: i64,
    threshold: i64,
    legal_date: Option<civil::Date>,
}

impl Wanted {
    fn threshold(stagnant: Stagnant) -> Self {
        Self {
            stage: None,
            reference_on: stagnant.last_movement_on,
            days: i64::from(stagnant.days),
            threshold: i64::from(stagnant.threshold),
            legal_date: None,
        }
    }

    fn statutory(alert: stall_periods::StatutoryAlert) -> Self {
        Self {
            stage: Some(alert.stage),
            reference_on: alert.reference_on,
            days: alert.days,
            threshold: alert.threshold,
            legal_date: Some(alert.legal_date),
        }
    }

    /// The open alert still stands for this: same stage, counted from the same date. A firm-threshold alert keeps
    /// standing until the case moves (its stored movement date is not refreshed).
    fn same_alert(&self, alert: &StagnationAlert) -> bool {
        alert.stage == self.stage
            && if alert.kind == KIND_THRESHOLD {
                self.reference_on <= alert.last_movement_on
            } else {
                self.reference_on == alert.last_movement_on
            }
    }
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

async fn open(case: &LegalCase, kind: &str, want: &Wanted) -> laravel::Result<StagnationAlert> {
    let alert = create!(StagnationAlert {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: case.responsible_user_id,
        last_movement_on: want.reference_on,
        days_without_movement: clamp_days(want.days),
        threshold_days: clamp_days(want.threshold),
        status: STATUS_OPEN,
        kind: kind,
        stage: want.stage.clone(),
        legal_date: want.legal_date,
    })
    .await?;

    // Ids, kinds, dates and numbers only: the sweep sees sealed cases too (#28).
    record_activity(
        Some(alert.firm_id),
        None,
        "stagnation_alert.opened",
        Some(SUBJECT_TYPE),
        Some(alert.id),
        json!({
            "legal_case_id": alert.legal_case_id,
            "kind": alert.kind,
            "stage": alert.stage,
            "last_movement_on": alert.last_movement_on,
            "days_without_movement": alert.days_without_movement,
            "threshold_days": alert.threshold_days,
            "legal_date": alert.legal_date,
        }),
    )
    .await?;

    crate::services::notifications::events::notify_stagnation_alert(case, &alert).await?;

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
        json!({ "legal_case_id": alert.legal_case_id, "kind": alert.kind, "reason": reason }),
    )
    .await?;

    Ok(())
}
