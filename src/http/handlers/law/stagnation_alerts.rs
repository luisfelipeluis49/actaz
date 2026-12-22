//! "Processos parados" (Jurídico, #31): open and dismissed stagnation alerts, and the dashboard widget.
//! Spec: `docs/domain/stagnation-alerts.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::hearing::CASES_MANAGE_PERMISSION;
use crate::models::stagnation_alert::{STATUS_DISMISSED, STATUS_OPEN};
use crate::models::task::has_permission;
use crate::models::{LegalCase, StagnationAlert, StagnationAlertPolicy, StagnationRulePolicy, User};
use crate::services::stagnation::sao_paulo_date;
use crate::support::practice_areas::PRACTICE_AREAS;

const PER_PAGE: u64 = 25;
/// Alerts shown on the dashboard widget.
const DASHBOARD_TOP: u64 = 5;

#[laravel::query]
#[derive(Serialize)]
pub struct AlertFilters {
    /// `mine`: alerts whose responsible lawyer is the user; `all`: every alert the user may see.
    #[default = "mine".to_string()]
    #[validate(one_of("mine", "all"))]
    pub scope: String,
    #[default = "open".to_string()]
    #[validate(one_of("open", "dismissed"))]
    pub status: String,
    pub practice_area: Option<String>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
}

#[derive(Serialize)]
pub struct AlertRow {
    id: i64,
    legal_case_id: i64,
    case_title: String,
    case_number: Option<String>,
    practice_area: Option<String>,
    responsible_name: Option<String>,
    last_movement_on: civil::Date,
    days_without_movement: i32,
    threshold_days: i32,
    status: String,
    /// `threshold` (#31) or a statutory kind (#106, `services::stall_periods`), with its stage and legal date.
    kind: String,
    stage: Option<String>,
    legal_date: Option<civil::Date>,
    dismissed_reason: Option<String>,
    dismissed_until: Option<civil::Date>,
    can_dismiss: bool,
}

#[derive(Serialize)]
struct AreaOption {
    value: &'static str,
    label: &'static str,
}

/// The dashboard widget's data: the user's open alerts (as responsible lawyer).
#[derive(Serialize)]
pub struct DashboardSummary {
    open_count: u64,
    top: Vec<AlertRow>,
}

impl DashboardSummary {
    pub fn open_count(&self) -> u64 {
        self.open_count
    }
}

fn filtered_alerts(user: &User, firm_id: i64, filters: &AlertFilters) -> laravel::db::Builder<StagnationAlert> {
    let mut query = visible_alerts(user.id, firm_id).filter(StagnationAlert::status.eq(status_of(filters)));
    if filters.scope == "mine" {
        query = query.filter(StagnationAlert::responsible_user_id.eq(user.id));
    }
    if let Some(area) = filters.practice_area.as_deref() {
        let in_area = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::practice_area.eq(area))
            .select_column(LegalCase::id);
        query = query.filter(StagnationAlert::legal_case_id.is_in(in_area));
    }
    query
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<AlertFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(StagnationAlertPolicy::view_any, ctx.firm.id).await?;

    let query = filtered_alerts(&user, ctx.firm.id, &filters);

    let page = query
        .order_by(StagnationAlert::days_without_movement.desc())
        .order_by(StagnationAlert::id.desc())
        .paginate(PER_PAGE)
        .await?
        .with_query_string();

    let rows = rows_for(&user, ctx.firm.id, page.items()).await?;
    let mut rows = rows.into_iter();
    let alerts = page.map(|_| rows.next().expect("one row per alert"));

    let practice_areas: Vec<AreaOption> = PRACTICE_AREAS
        .iter()
        .map(|(value, label)| AreaOption { value, label })
        .collect();
    let can_manage_rules = StagnationRulePolicy::view_any(&user, ctx.firm.id).await;
    let today = sao_paulo_date(laravel::now().timestamp())?;

    Ok(inertia::render(
        "Erp/Law/Stagnation/Index",
        props! {
            firm => ctx.firm,
            alerts => alerts,
            filters => filters,
            practice_areas => practice_areas,
            can_manage_rules => can_manage_rules,
            today => today,
        },
    )
    .without_ssr())
}

/// The dashboard prop (#31): `None` when the user may not view cases, so the dashboard never fails over it.
pub async fn dashboard_summary(user: &User, firm_id: i64) -> laravel::Result<Option<DashboardSummary>> {
    if !StagnationAlertPolicy::view_any(user, firm_id).await {
        return Ok(None);
    }

    let mine = visible_alerts(user.id, firm_id)
        .filter(StagnationAlert::status.eq(STATUS_OPEN) & StagnationAlert::responsible_user_id.eq(user.id));
    let open_count = mine.clone().count().await?;
    let alerts = mine
        .order_by(StagnationAlert::days_without_movement.desc())
        .order_by(StagnationAlert::id.desc())
        .limit(DASHBOARD_TOP)
        .get()
        .await?;
    let top = rows_for(user, firm_id, &alerts).await?;

    Ok(Some(DashboardSummary { open_count, top }))
}

/// The firm's alerts on cases this user may see (sealed-case helpers, #28).
pub fn visible_alerts(user_id: i64, firm_id: i64) -> laravel::db::Builder<StagnationAlert> {
    StagnationAlert::query().filter(
        StagnationAlert::firm_id.eq(firm_id)
            & StagnationAlert::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)),
    )
}

fn status_of(filters: &AlertFilters) -> &'static str {
    if filters.status == "dismissed" {
        STATUS_DISMISSED
    } else {
        STATUS_OPEN
    }
}

/// Rows for alerts already limited to visible cases; titles and numbers come from `LegalCase::text()`.
async fn rows_for(user: &User, firm_id: i64, alerts: &[StagnationAlert]) -> laravel::Result<Vec<AlertRow>> {
    let cases = load_cases(user, firm_id, alerts).await?;
    let names = load_names(alerts).await?;
    let can_manage = has_permission(user.id, firm_id, CASES_MANAGE_PERMISSION).await;

    Ok(alerts
        .iter()
        .map(|alert| {
            let can_dismiss = alert.is_open() && (can_manage || alert.responsible_user_id == Some(user.id));
            alert_row(alert, cases.get(&alert.legal_case_id), &names, can_dismiss)
        })
        .collect())
}

async fn load_cases(user: &User, firm_id: i64, alerts: &[StagnationAlert]) -> laravel::Result<HashMap<i64, LegalCase>> {
    let case_ids: Vec<i64> = alerts.iter().map(|a| a.legal_case_id).collect();
    let cases = LegalCase::query()
        .filter(LegalCase::id.is_in(case_ids) & LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?;
    Ok(cases.into_iter().map(|c| (c.id, c)).collect())
}

async fn load_names(alerts: &[StagnationAlert]) -> laravel::Result<HashMap<i64, String>> {
    let user_ids: Vec<i64> = alerts.iter().filter_map(|a| a.responsible_user_id).collect();
    let users = User::query().filter(User::id.is_in(user_ids)).get().await?;
    Ok(users.into_iter().map(|u| (u.id, u.name)).collect())
}

fn alert_row(
    alert: &StagnationAlert,
    case: Option<&LegalCase>,
    names: &HashMap<i64, String>,
    can_dismiss: bool,
) -> AlertRow {
    let text = case.map(LegalCase::text).unwrap_or_default();
    AlertRow {
        id: alert.id,
        legal_case_id: alert.legal_case_id,
        case_title: text.title,
        case_number: text.case_number,
        practice_area: case.and_then(|c| c.practice_area.clone()),
        responsible_name: alert.responsible_user_id.and_then(|id| names.get(&id).cloned()),
        last_movement_on: alert.last_movement_on,
        days_without_movement: alert.days_without_movement,
        threshold_days: alert.threshold_days,
        status: alert.status.clone(),
        kind: alert.kind.clone(),
        stage: alert.stage.clone(),
        legal_date: alert.legal_date,
        dismissed_reason: alert.dismissed_reason.clone(),
        dismissed_until: alert.dismissed_until,
        can_dismiss,
    }
}
