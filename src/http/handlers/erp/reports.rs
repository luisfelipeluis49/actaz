//! Management reports page and CSV export (#73, ADR 0069). `relatorios.ver` gates every tab; Financeiro also needs
//! `finance.view`. Both checks run before any filter is read, so a rejected viewer learns nothing from the query.

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::profile::FirmUserPolicy;
use crate::models::{Profile, ScheduledReportPolicy, User};
use crate::services::mail_outbox::OutboxFailureRow;
use crate::services::reports::schedules::{self, ScheduledReportView};
use crate::services::reports::{self, ReportQuery};

pub const PATH: &str = "/erp/relatorios";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/relatorios/{aba}/csv", export_csv);
    super::report_schedules::routes(route);
}

/// Tab-level permission, checked after the page permission and before any data is read.
async fn authorize_tab(user: &User, firm_id: i64, tab: &str) -> laravel::Result<()> {
    if !reports::TABS.contains(&tab) {
        return Err(laravel::abort(404));
    }
    if tab == "financeiro" {
        user.authorize(FirmUserPolicy::view_finance_reports, firm_id).await?;
    }
    if tab == "exito" {
        user.authorize(FirmUserPolicy::view_success_rate_report, firm_id)
            .await?;
    }
    Ok(())
}

async fn index(Authenticated(user): Authenticated<User>, Query(raw): Query<ReportQuery>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FirmUserPolicy::view_reports, firm_id).await?;
    let tab = raw.aba.clone().unwrap_or_else(|| "kpis".to_owned());
    authorize_tab(&user, firm_id, &tab).await?;
    let period = reports::parse_period(&raw, crate::services::crm_reports::current_month()?)?;
    let responsible = reports::parse_responsible(&raw)?;
    let report = reports::build(user.id, firm_id, &tab, &period, responsible, reports::today()?).await?;
    let members: Vec<_> = reports::members(firm_id)
        .await?
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    let (can_manage_schedules, scheduled_reports, schedule_outbox_failures) =
        load_schedule_props(&user, firm_id, ctx.membership.profile_id).await?;
    Ok(inertia::render(
        "Erp/Relatorios/Index",
        props! {
            firm => ctx.firm,
            tabs => reports::TABS,
            tab => tab,
            filters => json!({
                "de": period.filters.de(),
                "ate": period.filters.ate(),
                "responsavel": responsible,
            }),
            members => members,
            report => report,
            can_manage_schedules => can_manage_schedules,
            scheduled_reports => scheduled_reports,
            schedule_outbox_failures => schedule_outbox_failures,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn load_schedule_props(
    user: &User,
    firm_id: i64,
    profile_id: i64,
) -> laravel::Result<(bool, Vec<ScheduledReportView>, Vec<OutboxFailureRow>)> {
    let can_manage = ScheduledReportPolicy::manage(user, firm_id).await;
    let is_admin = matches!(Profile::find(profile_id).await?, Some(profile) if profile.name == "Administrator");
    let items = schedules::list_for_user(firm_id, user.id, can_manage).await?;
    let failures = schedules::recent_outbox_failures(firm_id, user.id, is_admin).await?;
    Ok((can_manage, items, failures))
}

async fn export_csv(
    Authenticated(user): Authenticated<User>,
    Params(tab): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FirmUserPolicy::view_reports, firm_id).await?;
    authorize_tab(&user, firm_id, &tab).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(firm_id, user.id).await?;
    let raw: ReportQuery = request.query().await?;
    let period = reports::parse_period(&raw, crate::services::crm_reports::current_month()?)?;
    let responsible = reports::parse_responsible(&raw)?;
    let report = reports::build(user.id, firm_id, &tab, &period, responsible, reports::today()?).await?;
    let row_count = report.rows.len();
    let body = reports::to_csv(&report);
    crate::services::export_guard::record_export(firm_id, user.id, &format!("reports_{tab}_csv"), row_count).await?;
    Ok(Download::new(format!("relatorio-{tab}.csv"), body.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}
