//! HTTP endpoints for managing scheduled management reports (#222).

use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::scheduled_report::{SUBJECT_TYPE, ScheduledReport, ScheduledReportPolicy, user_has_tab_permission};
use crate::models::{User, record_activity};
use crate::services::reports::{
    self,
    schedules::{self, RawScheduleInput},
};

use super::reports::PATH as REPORTS_PATH;

pub fn routes(route: &mut Router) {
    route.post("/erp/relatorios/agendamentos", store);
    route.patch("/erp/relatorios/agendamentos/{id}", update);
    route.post("/erp/relatorios/agendamentos/{id}/pausar", pause);
    route.post("/erp/relatorios/agendamentos/{id}/retomar", resume);
    route.post("/erp/relatorios/agendamentos/{id}/cancelar-inscricao", unsubscribe);
    route.post("/erp/relatorios/agendamentos/{id}/reinscrever", resubscribe);
    route.delete("/erp/relatorios/agendamentos/{id}", destroy);
}

#[laravel::input]
#[validate(authenticated)]
pub struct ScheduleInput {
    #[validate(
        required.message("Informe um nome para o agendamento."),
        max_length(120).message("O nome pode ter no máximo 120 caracteres.")
    )]
    pub name: String,
    #[validate(required.message("Selecione a aba do relatório."))]
    pub report_tab: String,
    #[validate(required.message("Selecione a frequência de envio."))]
    pub frequency: String,
    pub day_of_week: Option<i16>,
    pub day_of_month: Option<i16>,
    #[validate(
        required.message("Informe o período em meses."),
        min_value(1).message("Use um período entre 1 e 36 meses."),
        max_value(36).message("Use um período entre 1 e 36 meses.")
    )]
    pub period_months: i32,
    pub responsible_user_id: Option<i64>,
    pub recipient_user_ids: Vec<i64>,
}

impl ScheduleInput {
    fn as_raw(&self) -> RawScheduleInput<'_> {
        RawScheduleInput {
            name: &self.name,
            report_tab: &self.report_tab,
            frequency: &self.frequency,
            day_of_week: self.day_of_week,
            day_of_month: self.day_of_month,
            period_months: self.period_months,
            responsible_user_id: self.responsible_user_id,
            recipient_user_ids: &self.recipient_user_ids,
        }
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ScheduleInput>,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    user.authorize(ScheduledReportPolicy::manage, firm_id).await?;
    authorize_tab_if_known(user.id, firm_id, &input.report_tab).await?;

    let validated = schedules::validate_schedule(firm_id, input.as_raw()).await?;
    let now = laravel::now().timestamp();
    let next_run_at =
        schedules::compute_next_run_at(now, &validated.frequency, validated.day_of_week, validated.day_of_month)?;

    let schedule_id = schedules::insert_schedule(firm_id, user.id, &validated, next_run_at, now).await?;
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.created",
        schedule_id,
        &validated.report_tab,
    )
    .await?;

    Ok(Redirect::to(REPORTS_PATH).with("status", "Agendamento criado com sucesso."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ScheduleInput>,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::manage_report, &schedule).await?;
    authorize_tab_if_known(user.id, firm_id, &input.report_tab).await?;

    let validated = schedules::validate_schedule(firm_id, input.as_raw()).await?;
    let now = laravel::now().timestamp();
    let next_run_at =
        schedules::compute_next_run_at(now, &validated.frequency, validated.day_of_week, validated.day_of_month)?;

    schedules::update_schedule(firm_id, schedule.id, &validated, next_run_at, now).await?;
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.updated",
        schedule.id,
        &validated.report_tab,
    )
    .await?;

    Ok(Redirect::to(REPORTS_PATH).with("status", "Agendamento atualizado com sucesso."))
}

pub async fn pause(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::manage_report, &schedule).await?;

    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE scheduled_reports
         SET paused_at = COALESCE(paused_at, {now}), updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {schedule.id}"
    )
    .update()
    .await?;
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.paused",
        schedule.id,
        &schedule.report_tab,
    )
    .await?;
    Ok(Redirect::to(REPORTS_PATH).with("status", "Agendamento pausado."))
}

pub async fn resume(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::manage_report, &schedule).await?;

    let now = laravel::now().timestamp();
    let next_run_at =
        schedules::compute_next_run_at(now, &schedule.frequency, schedule.day_of_week, schedule.day_of_month)?;
    db::query!(
        "UPDATE scheduled_reports
         SET paused_at = NULL, next_run_at = {next_run_at}, updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {schedule.id}"
    )
    .update()
    .await?;
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.resumed",
        schedule.id,
        &schedule.report_tab,
    )
    .await?;
    Ok(Redirect::to(REPORTS_PATH).with("status", "Agendamento retomado."))
}

pub async fn unsubscribe(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::unsubscribe_self, &schedule)
        .await?;

    let now = laravel::now().timestamp();
    let updated = db::query!(
        "UPDATE scheduled_report_recipients
         SET unsubscribed_at = COALESCE(unsubscribed_at, {now})
         WHERE firm_id = {firm_id} AND scheduled_report_id = {schedule.id} AND user_id = {user.id}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(404));
    }
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.unsubscribed",
        schedule.id,
        &schedule.report_tab,
    )
    .await?;
    Ok(Redirect::to(REPORTS_PATH).with("status", "Inscrição cancelada para este relatório."))
}

pub async fn resubscribe(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::unsubscribe_self, &schedule)
        .await?;

    let updated = db::query!(
        "UPDATE scheduled_report_recipients
         SET unsubscribed_at = NULL
         WHERE firm_id = {firm_id} AND scheduled_report_id = {schedule.id} AND user_id = {user.id}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(404));
    }
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.resubscribed",
        schedule.id,
        &schedule.report_tab,
    )
    .await?;
    Ok(Redirect::to(REPORTS_PATH).with("status", "Inscrição reativada para este relatório."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let schedule = find_in_firm(firm_id, id).await?;
    user.authorize(ScheduledReportPolicy::manage_report, &schedule).await?;

    db::query!("DELETE FROM scheduled_reports WHERE firm_id = {firm_id} AND id = {schedule.id}")
        .delete()
        .await?;
    audit_schedule(
        firm_id,
        user.id,
        "reports.schedule.deleted",
        schedule.id,
        &schedule.report_tab,
    )
    .await?;
    Ok(Redirect::to(REPORTS_PATH).with("status", "Agendamento excluído."))
}

async fn find_in_firm(firm_id: i64, id: i64) -> laravel::Result<ScheduledReport> {
    ScheduledReport::query()
        .filter(ScheduledReport::firm_id.eq(firm_id) & ScheduledReport::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn authorize_tab_if_known(user_id: i64, firm_id: i64, tab: &str) -> laravel::Result<()> {
    if reports::TABS.contains(&tab) && !user_has_tab_permission(user_id, firm_id, tab).await {
        return Err(laravel::abort(403));
    }
    Ok(())
}

async fn audit_schedule(
    firm_id: i64,
    actor_id: i64,
    action: &str,
    schedule_id: i64,
    report_tab: &str,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some(SUBJECT_TYPE),
        Some(schedule_id),
        json!({ "scheduled_report_id": schedule_id, "report_tab": report_tab }),
    )
    .await?;
    Ok(())
}
