use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_TIMESHEET;
use crate::models::{FirmUser, LegalCase, Profile, SealedCaseView, User};
use crate::services::{crm_funnel::field_error, timesheets};

const INDEX: &str = "/erp/horas";

pub fn routes(route: &mut Router) {
    route.get(INDEX, index);
    route.post(INDEX, store);
    route.put("/erp/horas/{id}", update);
    route.delete("/erp/horas/{id}", destroy);
    route.post("/erp/horas/{id}/enviar", submit);
    route.get("/erp/horas/aprovacoes", approvals);
    route.post("/erp/horas/{id}/aprovacao", approve);
    route.post("/erp/horas/{id}/reabrir", reopen);
    route.get("/erp/horas/tarifas", rates);
    route.post("/erp/horas/tarifas/membros", update_member_rate);
    route.post("/erp/horas/tarifas/faixas", save_rate_band);
    route.get("/erp/horas/processos/{case_id}/configuracao", billing_config);
    route.post("/erp/horas/processos/{case_id}/configuracao", save_billing_config);
    route.get("/erp/horas/relatorio", report);
    route.get("/erp/horas/relatorio.csv", report_csv);
}

#[derive(db::FromRow)]
struct EntryRow {
    id: i64,
    legal_case_id: i64,
    case_title: String,
    worked_on: Date,
    minutes: i32,
    description: laravel::crypt::Encrypted<String>,
    billable: bool,
    status: String,
    membership_id: i64,
    member_id: i64,
    member_name: String,
    rate_cents_snapshot: Option<i64>,
    band_code_snapshot: Option<String>,
}

#[derive(db::FromRow, Serialize)]
struct RateBand {
    id: i64,
    code: String,
    name: String,
}

#[derive(db::FromRow, Serialize)]
struct CaseOption {
    id: i64,
    title: String,
}

#[derive(db::FromRow, Serialize)]
struct MemberRate {
    id: i64,
    name: String,
    default_hourly_rate_cents: Option<String>,
    rate_band_id: i64,
}

#[derive(db::FromRow, Serialize)]
struct BillingConfigProps {
    billing_mode: String,
    blended_rate_cents: Option<String>,
    mask_rates: bool,
}

#[derive(db::FromRow, Serialize)]
struct RateOverrideProp {
    rate_band_id: i64,
    rate_cents: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "timesheet.log").await?;
    require_permission(&user, ctx.firm.id, "law.cases.view").await?;
    let member_id = membership_id(&user, ctx.firm.id).await?;
    let is_admin = is_admin(&user, ctx.firm.id).await?;
    let rows = query!(
        "SELECT te.id, te.legal_case_id, COALESCE(lc.title, 'Processo') AS case_title, te.worked_on,
                te.minutes, te.description, te.billable, te.status, fu.id AS membership_id, fu.user_id AS member_id,
                u.name AS member_name, te.rate_cents_snapshot, te.band_code_snapshot
         FROM time_entries te
         JOIN firm_user fu ON fu.firm_id = te.firm_id AND fu.id = te.membership_id
         JOIN users u ON u.id = fu.user_id
         JOIN legal_cases lc ON lc.firm_id = te.firm_id AND lc.id = te.legal_case_id
         WHERE te.firm_id = {ctx.firm.id} AND te.membership_id = {member_id}
           AND te.worked_on >= date_trunc('week', now() AT TIME ZONE 'America/Sao_Paulo')::date
           AND te.worked_on < date_trunc('week', now() AT TIME ZONE 'America/Sao_Paulo')::date + 7
         ORDER BY te.worked_on DESC, te.id DESC"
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
        entries.push(entry_props(row, is_admin));
    }
    let cases = query!(
        "SELECT id, title FROM legal_cases WHERE firm_id = {ctx.firm.id} AND status IN ('active','suspended') ORDER BY title, id"
    )
    .select_as::<CaseOption>()
    .await?;
    let mut visible_cases = Vec::new();
    for case in cases {
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case.id)).await? {
            visible_cases.push(case);
        }
    }
    Ok(inertia::render(
        "Erp/Timesheets/Index",
        props! { firm => ctx.firm, entries => entries, cases => visible_cases, is_admin => is_admin },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct EntryPayload {
    legal_case_id: Option<Value>,
    worked_on: Option<Value>,
    duration: Option<Value>,
    description: Option<Value>,
    billable: Option<Value>,
}

pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "timesheet.log").await?;
    require_permission(&user, ctx.firm.id, "law.cases.view").await?;
    let payload: EntryPayload = request.parse()?;
    let case_id = parse_optional_id(payload.legal_case_id.as_ref(), "legal_case_id")?
        .ok_or_else(|| field_error("legal_case_id", "Selecione um processo."))?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_TIMESHEET).await?;
    let worked_on = parse_date(raw_text(payload.worked_on.as_ref()), "worked_on")?;
    let minutes = parse_minutes(raw_text(payload.duration.as_ref()))?;
    let description = parse_description(raw_text(payload.description.as_ref()))?;
    let billable = parse_billable(payload.billable.as_ref(), true)?;
    let membership_id = membership_id(&user, ctx.firm.id).await?;
    let encrypted = timesheets::encrypt_description(&description)?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        // The trigger takes the same transaction advisory lock and is the final concurrency guard.
        lock_member_day(firm_id, membership_id, &worked_on).await?;
        let current: i64 = query!(
            "SELECT COALESCE(SUM(minutes), 0) FROM time_entries
             WHERE firm_id = {firm_id} AND membership_id = {membership_id} AND worked_on = {worked_on}"
        )
        .scalar()
        .await?
        .unwrap_or_default();
        if current + i64::from(minutes) > 1440 {
            return Err(field_error("duration", "O total diário não pode ultrapassar 24 horas."));
        }
        let id = query!(
            "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, billable)
             VALUES ({firm_id}, {membership_id}, {case_id}, {worked_on}, {minutes}, {encrypted}, {billable}) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        log_activity(firm_id, user.id, "time_entry.created", id, "rascunho").await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::to(INDEX))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "timesheet.log").await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        let row = find_entry_for_update(firm_id, id).await?;
        let current_case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
        if row.member_id != user.id || !["rascunho", "enviado"].contains(&row.status.as_str()) {
            return Err(laravel::abort(403));
        }
        let payload: EntryPayload = request.parse()?;
        let case_id = parse_optional_id(payload.legal_case_id.as_ref(), "legal_case_id")?.unwrap_or(row.legal_case_id);
        let destination_case = if case_id == row.legal_case_id {
            current_case.clone()
        } else {
            LegalCase::find_visible(user.id, firm_id, case_id).await?
        };
        SealedCaseView::record(user.id, &current_case, SURFACE_TIMESHEET).await?;
        if case_id != row.legal_case_id {
            SealedCaseView::record(user.id, &destination_case, SURFACE_TIMESHEET).await?;
        }
        let worked_on = parse_date(raw_text(payload.worked_on.as_ref()), "worked_on")?;
        let minutes = parse_minutes(raw_text(payload.duration.as_ref()))?;
        let description = parse_description(raw_text(payload.description.as_ref()))?;
        let encrypted = timesheets::encrypt_description(&description)?;
        let billable = parse_billable(payload.billable.as_ref(), row.billable)?;
        lock_member_days(firm_id, row.membership_id, &row.worked_on, &worked_on).await?;
        let current: i64 = query!(
            "SELECT COALESCE(SUM(minutes), 0) FROM time_entries
             WHERE firm_id = {firm_id} AND membership_id = {row.membership_id} AND worked_on = {worked_on} AND id <> {id}"
        )
        .scalar()
        .await?
        .unwrap_or_default();
        if current + i64::from(minutes) > 1440 {
            return Err(field_error("duration", "O total diário não pode ultrapassar 24 horas."));
        }
        let changed = query!(
            "UPDATE time_entries SET legal_case_id = {case_id}, worked_on = {worked_on}, minutes = {minutes},
             description = {encrypted}, billable = {billable}, updated_at = now()
             WHERE firm_id = {firm_id} AND id = {id} AND membership_id = {row.membership_id}
               AND legal_case_id = {row.legal_case_id} AND status = {row.status} RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if changed.is_none() {
            return Err(laravel::abort(409));
        }
        log_activity(firm_id, user.id, "time_entry.updated", id, &row.status).await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::to(INDEX))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "timesheet.log").await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        let row = find_entry_for_update(firm_id, id).await?;
        let case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
        if row.member_id != user.id || !["rascunho", "enviado"].contains(&row.status.as_str()) {
            return Err(laravel::abort(403));
        }
        SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        let deleted = query!(
            "DELETE FROM time_entries WHERE firm_id = {firm_id} AND id = {id}
            AND legal_case_id = {row.legal_case_id} AND status = {row.status} RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if deleted.is_none() {
            return Err(laravel::abort(409));
        }
        log_activity(firm_id, user.id, "time_entry.deleted", id, &row.status).await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::to(INDEX))
}

pub async fn submit(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_permission(&user, ctx.firm.id, "timesheet.log").await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| {
        let row = find_entry_for_update(firm_id, id).await?;
        let case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
        if row.member_id != user.id || row.status != "rascunho" {
            return Err(laravel::abort(403));
        }
        SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        let changed = query!(
            "UPDATE time_entries SET status = 'enviado', updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id} AND legal_case_id = {row.legal_case_id}
              AND status = 'rascunho' RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if changed.is_none() {
            return Err(laravel::abort(409));
        }
        log_activity(firm_id, user.id, "time_entry.submitted", id, "enviado").await
    })
    .await?;
    Ok(Redirect::to(INDEX))
}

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

pub async fn rates(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let bands = query!("SELECT id, code, name FROM rate_bands WHERE firm_id = {ctx.firm.id} ORDER BY id")
        .select_as::<RateBand>()
        .await?;
    let members = query!(
        "SELECT fu.id, u.name, fu.default_hourly_rate_cents::text AS default_hourly_rate_cents, rb.id AS rate_band_id
         FROM firm_user fu JOIN users u ON u.id = fu.user_id JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         WHERE fu.firm_id = {ctx.firm.id} AND fu.active ORDER BY u.name, fu.id"
    ).select_as::<MemberRate>().await?;
    let cases = query!(
        "SELECT id, title FROM legal_cases WHERE firm_id = {ctx.firm.id} AND status IN ('active','suspended') ORDER BY title, id"
    )
    .select_as::<CaseOption>()
    .await?;
    let mut visible_cases = Vec::new();
    for case in cases {
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case.id)).await? {
            visible_cases.push(case);
        }
    }
    Ok(inertia::render(
        "Erp/Timesheets/Rates",
        props! { firm => ctx.firm, bands => bands, members => members, cases => visible_cases },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct RateBandPayload {
    rate_band_id: Option<i64>,
    code: Option<String>,
    name: Option<String>,
}

pub async fn save_rate_band(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let payload: RateBandPayload = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(id) = payload.rate_band_id {
        let exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND id = {id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if !exists {
            return Err(laravel::abort(404));
        }
        let name = clean_required(payload.name.as_deref(), "name", 100)?;
        query!("UPDATE rate_bands SET name = {name} WHERE firm_id = {firm_id} AND id = {id}")
            .update()
            .await?;
    } else {
        let name = clean_required(payload.name.as_deref(), "name", 100)?;
        let code = payload.code.as_deref().unwrap_or_default().trim();
        if code.is_empty()
            || code.len() > 48
            || !code
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(field_error(
                "code",
                "Use um código único com letras minúsculas, números e sublinhado.",
            ));
        }
        let collision = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND code = {code})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if collision {
            return Err(field_error("code", "Já existe uma faixa com esse código."));
        }
        query!("INSERT INTO rate_bands (firm_id, code, name) VALUES ({firm_id}, {code}, {name})")
            .insert()
            .await?;
    }
    Ok(Redirect::to("/erp/horas/tarifas"))
}

#[laravel::input]
#[validate(authenticated)]
struct MemberRatePayload {
    membership_id: Option<i64>,
    rate_band_id: Option<i64>,
    hourly_rate_cents: Option<String>,
}

pub async fn update_member_rate(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let payload: MemberRatePayload = request.parse()?;
    let member = payload
        .membership_id
        .ok_or_else(|| field_error("membership_id", "Selecione o membro."))?;
    let member_exists =
        query!("SELECT EXISTS(SELECT 1 FROM firm_user WHERE firm_id = {ctx.firm.id} AND id = {member})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    if !member_exists {
        return Err(laravel::abort(404));
    }
    let band = payload
        .rate_band_id
        .ok_or_else(|| field_error("rate_band_id", "Selecione a faixa."))?;
    let band_exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {ctx.firm.id} AND id = {band})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !band_exists {
        return Err(laravel::abort(404));
    }
    let rate = parse_cents(payload.hourly_rate_cents.as_deref())?;
    query!("UPDATE firm_user SET rate_band_id = {band}, default_hourly_rate_cents = {rate}, updated_at = now() WHERE firm_id = {ctx.firm.id} AND id = {member}")
        .update().await?;
    Ok(Redirect::to("/erp/horas/tarifas"))
}

pub async fn billing_config(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let config = query!("SELECT billing_mode, blended_rate_cents::text AS blended_rate_cents, mask_rates FROM case_billing_configs WHERE firm_id = {ctx.firm.id} AND legal_case_id = {case_id}")
        .select_as::<BillingConfigProps>().await?.into_iter().next();
    let bands = query!("SELECT id, code, name FROM rate_bands WHERE firm_id = {ctx.firm.id} ORDER BY id")
        .select_as::<RateBand>()
        .await?;
    let overrides = query!("SELECT rate_band_id, rate_cents::text AS rate_cents FROM case_rate_overrides WHERE firm_id = {ctx.firm.id} AND legal_case_id = {case_id}")
        .select_as::<RateOverrideProp>().await?;
    let warning = report_warning(ctx.firm.id, case_id).await?;
    Ok(inertia::render("Erp/Timesheets/BillingConfig", props! { firm => ctx.firm, legal_case => case, config => config, bands => bands, overrides => overrides, warning => warning })
        .without_ssr().encrypt_history(true).with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct BillingPayload {
    billing_mode: Option<String>,
    blended_rate_cents: Option<String>,
    mask_rates: Option<bool>,
    overrides: Option<std::collections::BTreeMap<String, String>>,
}

pub async fn save_billing_config(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let payload: BillingPayload = request.parse()?;
    let firm_id = ctx.firm.id;
    let mut overrides = std::collections::BTreeMap::new();
    for (band_id, value) in payload.overrides.unwrap_or_default() {
        let band_id = band_id
            .parse::<i64>()
            .map_err(|_| field_error("overrides", "Faixa inválida."))?;
        let exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND id = {band_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if !exists {
            return Err(laravel::abort(404));
        }
        overrides.insert(band_id, value);
    }
    let mode = payload.billing_mode.unwrap_or_default();
    if !["por_hora", "fixo", "mensal", "blended"].contains(&mode.as_str()) {
        return Err(field_error("billing_mode", "Modo de cobrança inválido."));
    }
    let blended = if mode == "blended" {
        Some(
            parse_cents(payload.blended_rate_cents.as_deref())?
                .ok_or_else(|| field_error("blended_rate_cents", "Informe a tarifa blended."))?,
        )
    } else {
        None
    };
    let mask = payload.mask_rates.unwrap_or(false);
    db::transaction(async |_| {
        query!(
            "INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, blended_rate_cents, mask_rates)
            VALUES ({firm_id}, {case_id}, {mode}, {blended}, {mask}) ON CONFLICT (firm_id, legal_case_id)
            DO UPDATE SET billing_mode = EXCLUDED.billing_mode, blended_rate_cents = EXCLUDED.blended_rate_cents,
                mask_rates = EXCLUDED.mask_rates"
        )
        .insert()
        .await?;
        query!("DELETE FROM case_rate_overrides WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
            .delete()
            .await?;
        for (band_id, override_value) in overrides {
            if override_value.trim().is_empty() {
                continue;
            }
            let rate =
                parse_cents(Some(&override_value))?.ok_or_else(|| field_error("overrides", "Tarifa inválida."))?;
            query!(
                "INSERT INTO case_rate_overrides (firm_id, legal_case_id, rate_band_id, rate_cents)
                SELECT {firm_id}, {case_id}, id, {rate} FROM rate_bands WHERE firm_id = {firm_id} AND id = {band_id}"
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await?;
    Ok(Redirect::to(format!("/erp/horas/processos/{case_id}/configuracao")))
}

#[laravel::query]
pub struct ReportFilters {
    case_id: Option<i64>,
    from: Option<String>,
    until: Option<String>,
}

pub async fn report(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ReportFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case_id = filters
        .case_id
        .ok_or_else(|| field_error("case_id", "Selecione o processo."))?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let from = filters.from.unwrap_or_else(|| "1900-01-01".into());
    let until = filters.until.unwrap_or_else(|| "2999-12-31".into());
    from.parse::<Date>()
        .map_err(|_| field_error("from", "Data inicial inválida."))?;
    until
        .parse::<Date>()
        .map_err(|_| field_error("until", "Data final inválida."))?;
    if from > until {
        return Err(field_error("until", "A data final deve ser posterior à inicial."));
    }
    let rows = report_rows(ctx.firm.id, case_id, &from, &until).await?;
    let config = report_config(ctx.firm.id, case_id).await?;
    let report = make_report(ctx.firm.id, case_id, rows, &config).await?;
    Ok(inertia::render(
        "Erp/Timesheets/Report",
        props! { firm => ctx.firm, case_id => case.id, report_title => "Relatório de atividades jurídicas", report => report, from => from, until => until },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn report_csv(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ReportFilters>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let case_id = filters
        .case_id
        .ok_or_else(|| field_error("case_id", "Selecione o processo."))?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let from = filters.from.unwrap_or_else(|| "1900-01-01".into());
    let until = filters.until.unwrap_or_else(|| "2999-12-31".into());
    from.parse::<Date>()
        .map_err(|_| field_error("from", "Data inicial inválida."))?;
    until
        .parse::<Date>()
        .map_err(|_| field_error("until", "Data final inválida."))?;
    if from > until {
        return Err(field_error("until", "A data final deve ser posterior à inicial."));
    }
    let config = report_config(ctx.firm.id, case_id).await?;
    let rows = report_rows(ctx.firm.id, case_id, &from, &until).await?;
    let report = make_report(ctx.firm.id, case_id, rows, &config).await?;
    let row_count = report.lines.len();
    let csv = report_to_csv(&report);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "timesheets_csv", row_count).await?;
    Ok(Download::new("relatorio-horas.csv", csv)
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

#[derive(db::FromRow)]
struct ReportRow {
    worked_on: Date,
    minutes: i32,
    billable: bool,
    member_name: String,
    band_code: String,
    band_name: String,
    rate_cents: i64,
}

#[derive(Serialize)]
struct ReportLine {
    date: Date,
    description: String,
    minutes: i32,
    billable: bool,
    hours: String,
    band: String,
    member_name: Option<String>,
    rate_cents: Option<String>,
    amount_cents: Option<String>,
}

#[derive(Serialize)]
struct BandSubtotal {
    band: String,
    hours: String,
    rate_cents: String,
    amount_cents: String,
}

#[derive(Serialize)]
struct ReportView {
    lines: Vec<ReportLine>,
    subtotals: Vec<BandSubtotal>,
    total_minutes: i64,
    total_hours: String,
    billable_hours: String,
    non_billable_hours: String,
    total_amount_cents: String,
    masked: bool,
    warning: bool,
}

async fn report_rows(firm_id: i64, case_id: i64, from: &str, until: &str) -> laravel::Result<Vec<ReportRow>> {
    query!(
        "SELECT te.worked_on, te.minutes, te.billable, u.name AS member_name,
            COALESCE(te.band_code_snapshot, rb.code) AS band_code,
            COALESCE((SELECT snap.name FROM rate_bands snap WHERE snap.firm_id = te.firm_id AND snap.code = te.band_code_snapshot), rb.name) AS band_name,
            te.rate_cents_snapshot AS rate_cents
         FROM time_entries te JOIN firm_user fu ON fu.firm_id = te.firm_id AND fu.id = te.membership_id
         JOIN users u ON u.id = fu.user_id JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         WHERE te.firm_id = {firm_id} AND te.legal_case_id = {case_id} AND te.status IN ('aprovado','faturado')
            AND te.worked_on BETWEEN {from}::date AND {until}::date ORDER BY te.worked_on, te.id"
    ).select_as::<ReportRow>().await
}

#[derive(db::FromRow)]
struct ReportConfig {
    billing_mode: String,
    mask_rates: bool,
}

async fn report_config(firm_id: i64, case_id: i64) -> laravel::Result<ReportConfig> {
    Ok(query!("SELECT billing_mode, mask_rates FROM case_billing_configs WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
        .select_as::<ReportConfig>().await?.into_iter().next().unwrap_or(ReportConfig { billing_mode: "por_hora".into(), mask_rates: false }))
}

async fn make_report(
    firm_id: i64,
    case_id: i64,
    rows: Vec<ReportRow>,
    config: &ReportConfig,
) -> laravel::Result<ReportView> {
    let mut lines = Vec::new();
    let mut total_minutes = 0_i64;
    let mut billable_minutes = 0_i64;
    let mut non_billable_minutes = 0_i64;
    let mut total_amount = 0_i64;
    let mut rate_set = std::collections::BTreeSet::new();
    let mut subtotal_map: std::collections::BTreeMap<(String, i64), (String, i64, i64)> = Default::default();
    for row in rows {
        total_minutes += i64::from(row.minutes);
        if row.billable {
            billable_minutes += i64::from(row.minutes);
        } else {
            non_billable_minutes += i64::from(row.minutes);
        }
        let rate = row.rate_cents;
        let amount = if row.billable {
            timesheets::amount_cents(rate, row.minutes).ok_or_else(|| laravel::abort(422))?
        } else {
            0
        };
        if row.billable {
            total_amount += amount;
            rate_set.insert(rate);
            let subtotal = subtotal_map
                .entry((row.band_code.clone(), rate))
                .or_insert((row.band_name.clone(), 0, 0));
            subtotal.1 += i64::from(row.minutes);
            subtotal.2 += amount;
        }
        lines.push(ReportLine {
            date: row.worked_on,
            // Rule 17: this print/CSV output is prepared for a third party, so internal work notes stay private.
            description: "Atividade jurídica".to_string(),
            minutes: row.minutes,
            billable: row.billable,
            hours: timesheets::format_hours(i64::from(row.minutes)),
            band: if config.mask_rates {
                String::new()
            } else {
                row.band_name
            },
            member_name: if config.mask_rates { None } else { Some(row.member_name) },
            rate_cents: if config.mask_rates {
                None
            } else {
                Some(rate.to_string())
            },
            amount_cents: if config.mask_rates {
                None
            } else {
                Some(amount.to_string())
            },
        });
    }
    if matches!(config.billing_mode.as_str(), "fixo" | "mensal")
        && let Some(contracted) =
            query!("SELECT contracted_fee_cents FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten()
    {
        total_amount = contracted;
    }
    let band_subtotals = subtotal_map
        .into_iter()
        .map(|((_, rate), (band, minutes, amount))| BandSubtotal {
            band,
            hours: timesheets::format_hours(minutes),
            rate_cents: rate.to_string(),
            amount_cents: amount.to_string(),
        })
        .collect();
    let warning = config.mask_rates && config.billing_mode == "por_hora" && rate_set.len() > 1;
    Ok(ReportView {
        lines,
        subtotals: if warning { band_subtotals } else { Vec::new() },
        total_minutes,
        total_hours: timesheets::format_hours(total_minutes),
        billable_hours: timesheets::format_hours(billable_minutes),
        non_billable_hours: timesheets::format_hours(non_billable_minutes),
        total_amount_cents: total_amount.to_string(),
        masked: config.mask_rates,
        warning,
    })
}

fn report_to_csv(report: &ReportView) -> String {
    let mut rows = vec!["Data,Atividade,Tipo de hora,Faixa,Integrante,Horas,Valor por hora,Valor".to_string()];
    for line in &report.lines {
        rows.push(
            [
                line.date.to_string(),
                line.description.clone(),
                if line.billable {
                    "Faturável".into()
                } else {
                    "Não faturável".into()
                },
                line.band.clone(),
                line.member_name.clone().unwrap_or_default(),
                line.hours.clone(),
                line.rate_cents.clone().unwrap_or_default(),
                line.amount_cents.clone().unwrap_or_default(),
            ]
            .iter()
            .map(|cell| timesheets::csv_cell(cell))
            .collect::<Vec<_>>()
            .join(","),
        );
    }
    if report.warning {
        for subtotal in &report.subtotals {
            rows.push(
                [
                    "Subtotal por faixa".to_string(),
                    subtotal.band.clone(),
                    String::new(),
                    subtotal.band.clone(),
                    String::new(),
                    subtotal.hours.clone(),
                    subtotal.rate_cents.clone(),
                    subtotal.amount_cents.clone(),
                ]
                .iter()
                .map(|cell| timesheets::csv_cell(cell))
                .collect::<Vec<_>>()
                .join(","),
            );
        }
    }
    rows.push(
        [
            "Total de horas".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.total_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Horas faturáveis".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.billable_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Horas não faturáveis".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.non_billable_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Valor total".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.total_amount_cents.clone(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.join("\r\n")
}

async fn report_warning(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let config = report_config(firm_id, case_id).await?;
    if !config.mask_rates || config.billing_mode != "por_hora" {
        return Ok(false);
    }
    let distinct = query!(
        "SELECT count(DISTINCT COALESCE(o.rate_cents, fu.default_hourly_rate_cents))
         FROM firm_user fu JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         LEFT JOIN case_rate_overrides o ON o.firm_id = fu.firm_id AND o.legal_case_id = {case_id} AND o.rate_band_id = fu.rate_band_id
         WHERE fu.firm_id = {firm_id} AND COALESCE(o.rate_cents, fu.default_hourly_rate_cents) IS NOT NULL"
    ).scalar::<i64>().await?.unwrap_or_default();
    Ok(distinct > 1)
}

fn entry_props(row: EntryRow, admin: bool) -> Value {
    let mut props = json!({
        "id": row.id,
        "legal_case_id": row.legal_case_id,
        "case_title": row.case_title,
        "worked_on": row.worked_on,
        "minutes": row.minutes,
        "description": row.description.as_str(),
        "billable": row.billable,
        "status": row.status,
        "member_id": row.member_id,
    });
    if admin {
        props["member_name"] = json!(row.member_name);
        props["rate_cents"] = json!(row.rate_cents_snapshot.map(|rate| rate.to_string()));
        props["amount_cents"] = json!(if !row.billable && row.rate_cents_snapshot.is_some() {
            Some("0".to_string())
        } else {
            row.rate_cents_snapshot
                .and_then(|rate| timesheets::amount_cents(rate, row.minutes))
                .map(|amount| amount.to_string())
        });
        props["band_code"] = json!(row.band_code_snapshot);
    }
    props
}

async fn find_entry_for_update(firm_id: i64, id: i64) -> laravel::Result<EntryRow> {
    query!(
        "SELECT te.id, te.legal_case_id, lc.title AS case_title, te.worked_on, te.minutes, te.description,
                te.billable, te.status, fu.id AS membership_id, fu.user_id AS member_id, u.name AS member_name,
                te.rate_cents_snapshot, te.band_code_snapshot
         FROM time_entries te JOIN legal_cases lc ON lc.firm_id = te.firm_id AND lc.id = te.legal_case_id
         JOIN firm_user fu ON fu.firm_id = te.firm_id AND fu.id = te.membership_id JOIN users u ON u.id = fu.user_id
         WHERE te.firm_id = {firm_id} AND te.id = {id} FOR UPDATE OF te"
    )
    .select_as::<EntryRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

async fn log_activity(firm_id: i64, user_id: i64, action: &str, entry_id: i64, status: &str) -> laravel::Result<()> {
    let metadata = json!({"id": entry_id, "status": status});
    query!(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES ({firm_id}, {user_id}, {action}, 'time_entry', {entry_id}, {metadata}, now())"
    )
    .insert()
    .await?;
    Ok(())
}

async fn lock_member_day(firm_id: i64, membership_id: i64, date: &Date) -> laravel::Result<()> {
    lock_member_days(firm_id, membership_id, date, date).await
}

async fn lock_member_days(
    firm_id: i64,
    membership_id: i64,
    first_date: &Date,
    second_date: &Date,
) -> laravel::Result<()> {
    let first_key = format!("{firm_id}:{membership_id}:{first_date}");
    let second_key = format!("{firm_id}:{membership_id}:{second_date}");
    query!("SELECT pg_advisory_xact_lock(LEAST(hashtextextended({first_key}, 0), hashtextextended({second_key}, 0)))")
        .statement()
        .await?;
    query!(
        "SELECT pg_advisory_xact_lock(GREATEST(hashtextextended({first_key}, 0), hashtextextended({second_key}, 0)))"
    )
    .statement()
    .await?;
    Ok(())
}

async fn membership_id(user: &User, firm_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user.id} AND active = TRUE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn require_permission(user: &User, firm_id: i64, permission: &str) -> laravel::Result<()> {
    if FirmUser::user_has_permission(user.id, firm_id, permission).await? {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

async fn require_admin(user: &User, firm_id: i64) -> laravel::Result<()> {
    if is_admin(user, firm_id).await? {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

async fn is_admin(user: &User, firm_id: i64) -> laravel::Result<bool> {
    let Some(member) = FirmUser::active_in_firm(user.id, firm_id).await? else {
        return Ok(false);
    };
    Ok(matches!(Profile::find(member.profile_id).await?, Some(profile) if profile.name == "Administrator"))
}

fn parse_date(value: Option<&str>, field: &str) -> laravel::Result<Date> {
    let value = value.ok_or_else(|| field_error(field, "Informe a data."))?;
    value
        .parse::<Date>()
        .map_err(|_| field_error(field, "Informe uma data válida."))
}

fn parse_minutes(value: Option<&str>) -> laravel::Result<i32> {
    value
        .and_then(timesheets::parse_duration)
        .ok_or_else(|| field_error("duration", "Use minutos, 1h30 ou 1:30, entre 1 minuto e 24 horas."))
}

fn raw_text(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

fn parse_optional_id(value: Option<&Value>, field: &str) -> laravel::Result<Option<i64>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let parsed = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|id| id.parse::<i64>().ok()))
        .ok_or_else(|| field_error(field, "Identificador inválido."))?;
    Ok(Some(parsed))
}

fn parse_billable(value: Option<&Value>, default: bool) -> laravel::Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::String(value)) if value == "true" => Ok(true),
        Some(Value::String(value)) if value == "false" => Ok(false),
        Some(_) => Err(field_error("billable", "Informe se a atividade é faturável.")),
    }
}

fn parse_description(value: Option<&str>) -> laravel::Result<String> {
    let description = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error("description", "Informe a atividade."))?;
    if description.chars().count() > 500 {
        return Err(field_error("description", "A descrição deve ter até 500 caracteres."));
    }
    Ok(description.to_string())
}

fn clean_required(value: Option<&str>, field: &str, max_chars: usize) -> laravel::Result<String> {
    let value = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error(field, "Informe um nome."))?;
    if value.chars().count() > max_chars {
        return Err(field_error(field, "O nome excede o limite de caracteres."));
    }
    Ok(value.to_string())
}

fn parse_cents(value: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let cents = value
        .parse::<i64>()
        .map_err(|_| field_error("hourly_rate_cents", "Informe o valor em centavos."))?;
    if !(0..=1_000_000_000_000).contains(&cents) {
        return Err(field_error("hourly_rate_cents", "Valor em centavos fora do limite."));
    }
    Ok(Some(cents))
}
