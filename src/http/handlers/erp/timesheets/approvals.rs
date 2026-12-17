use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{Page, props};
use laravel::prelude::*;
use laravel::{db, inertia};

use super::EntryRow;
use super::entries::{entry_props, find_entry_for_update, log_activity};
use super::support::{is_admin, require_permission};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_TIMESHEET;
use crate::models::{FirmUser, LegalCase, SealedCaseView, User};
use crate::services::crm_funnel::field_error;
use crate::services::timesheets;

pub async fn approvals(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "law.cases.view").await?;
    let admin = is_admin(&user, ctx.firm.id).await?;
    if !admin && !FirmUser::user_has_permission(user.id, ctx.firm.id, "timesheet.approve").await? {
        // A responsible lawyer may approve only the cases assigned to them.
        if !query!(
            "SELECT EXISTS(SELECT 1 FROM legal_cases WHERE firm_id = {ctx.firm.id} AND responsible_user_id = {user.id})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
        {
            return Err(laravel::abort(403));
        }
    }
    let rows = query!(
        "SELECT te.id, te.legal_case_id, lc.title AS case_title, te.worked_on, te.minutes, te.description,
                te.billable, te.status, fu.id AS membership_id, fu.user_id AS member_id, u.name AS member_name,
                te.rate_cents_snapshot, te.band_code_snapshot
         FROM time_entries te JOIN legal_cases lc ON lc.firm_id = te.firm_id AND lc.id = te.legal_case_id
         JOIN firm_user fu ON fu.firm_id = te.firm_id AND fu.id = te.membership_id JOIN users u ON u.id = fu.user_id
         WHERE te.firm_id = {ctx.firm.id} AND te.status = 'enviado'
           AND ({admin} OR lc.responsible_user_id = {user.id})
         ORDER BY te.worked_on, te.id"
    )
    .select_as::<EntryRow>()
    .await?;
    let mut entries = Vec::new();
    let mut viewed_cases = std::collections::BTreeSet::new();
    for row in rows {
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(row.legal_case_id)).await? {
            continue;
        }
        if viewed_cases.insert(row.legal_case_id) {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, row.legal_case_id).await?;
            SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        }
        entries.push(entry_props(row, admin));
    }
    Ok(inertia::render(
        "Erp/Timesheets/Approvals",
        props! { firm => ctx.firm, entries => entries },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn approve(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        let row = find_entry_for_update(firm_id, id).await?;
        let case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
        if row.status != "enviado" {
            return Err(laravel::abort(409));
        }
        let admin = is_admin(&user, firm_id).await?;
        if !admin && case.responsible_user_id != Some(user.id) {
            return Err(laravel::abort(403));
        }
        let author_user_id = query!("SELECT user_id FROM firm_user WHERE firm_id = {firm_id} AND id = {row.membership_id}")
            .scalar::<i64>()
            .await?;
        crate::services::sod::enforce(
            firm_id,
            user.id,
            author_user_id,
            crate::services::sod::SodRule::TimesheetApprove,
            "TimeEntry",
            id,
        )
        .await?;
        SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        let rate = timesheets::rate_for_entry(firm_id, row.legal_case_id, row.membership_id)
            .await?
            .ok_or_else(|| field_error("rate", "Cadastre uma tarifa para a faixa antes de aprovar."))?;
        let band = timesheets::band_code_for_membership(firm_id, row.membership_id)
            .await?
            .ok_or_else(|| field_error("rate_band", "Cadastre uma faixa para o membro."))?;
        let changed = query!(
            "UPDATE time_entries SET status = 'aprovado', rate_cents_snapshot = {rate}, band_code_snapshot = {band}, updated_at = now()
             WHERE firm_id = {firm_id} AND id = {id} AND legal_case_id = {row.legal_case_id} AND status = 'enviado' RETURNING id"
        ).scalar::<i64>().await?;
        if changed.is_none() {
            return Err(laravel::abort(409));
        }
        log_activity(firm_id, user.id, "time_entry.approved", id, "aprovado").await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::to("/erp/horas/aprovacoes"))
}

pub async fn reopen(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    if !is_admin(&user, ctx.firm.id).await? {
        return Err(laravel::abort(403));
    }
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        let row = find_entry_for_update(firm_id, id).await?;
        let case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
        if row.status != "aprovado" {
            return Err(laravel::abort(409));
        }
        SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        let changed = query!(
            "UPDATE time_entries SET status = 'enviado', rate_cents_snapshot = NULL,
            band_code_snapshot = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id} AND legal_case_id = {row.legal_case_id}
              AND status = 'aprovado' RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if changed.is_none() {
            return Err(laravel::abort(409));
        }
        log_activity(firm_id, user.id, "time_entry.reopened", id, "enviado").await
    })
    .await?;
    Ok(Redirect::to("/erp/horas/aprovacoes"))
}
