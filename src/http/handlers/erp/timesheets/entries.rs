use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use laravel::{db, inertia};
use serde_json::{Value, json};

use super::support::{is_admin, parse_optional_id, raw_text, require_permission};
use super::{CaseOption, EntryRow, INDEX};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_TIMESHEET;
use crate::models::{LegalCase, SealedCaseView, User};
use crate::services::crm_funnel::field_error;
use crate::services::timesheets;
use crate::services::timesheets::entries::{
    NewEntry, create_entry, lock_member_days, log_activity, membership_id, parse_billable, parse_date,
    parse_description, parse_minutes, require_entry_access,
};
use crate::support::lenient_encrypted::shown;

#[laravel::query]
pub struct WeekFilters {
    /// Any day of the week to show. What is not a day shows the current week.
    pub semana: Option<String>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<WeekFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_entry_access(&user, ctx.firm.id).await?;
    let week = shown_week(filters.semana.as_deref())?;
    let next = week.checked_add(7.days())?;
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
           AND te.worked_on >= {week} AND te.worked_on < {next}
         ORDER BY te.worked_on DESC, te.id DESC"
    )
    .select_as::<EntryRow>()
    .await?;
    let entries = visible_entries(&user, ctx.firm.id, rows, is_admin).await?;
    let visible_cases = visible_case_options(&user, ctx.firm.id).await?;
    let waiting = older_drafts(&user, ctx.firm.id, member_id, week).await?;
    Ok(inertia::render(
        "Erp/Timesheets/Index",
        props! { firm => ctx.firm, entries => entries, cases => visible_cases, is_admin => is_admin,
        week => week, older_drafts => waiting },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// The Monday of the week that is asked for, or of the current one.
fn shown_week(asked: Option<&str>) -> laravel::Result<Date> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    // Far from the limits of a date, so that no neighbouring week falls outside them.
    let day = asked
        .and_then(|day| day.parse::<Date>().ok())
        .filter(|day| (2000..=2100).contains(&day.year()))
        .unwrap_or(today);
    Ok(day.checked_sub(i64::from(day.weekday().to_monday_zero_offset()).days())?)
}

/// The drafts of the person before this week: they are neither approved nor billed until somebody sends them. Only on
/// cases the person still sees, because the others cannot be sent from this screen either.
async fn older_drafts(user: &User, firm_id: i64, member_id: i64, week: Date) -> laravel::Result<Option<Value>> {
    let rows = query!(
        "SELECT legal_case_id, worked_on, minutes FROM time_entries
         WHERE firm_id = {firm_id} AND membership_id = {member_id} AND status = 'rascunho' AND worked_on < {week}
         ORDER BY worked_on DESC, id DESC"
    )
    .select_as::<(i64, Date, i32)>()
    .await?;
    let mut waiting = Vec::new();
    for (case_id, day, minutes) in rows {
        if LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
            waiting.push((day, i64::from(minutes)));
        }
    }
    let minutes: i64 = waiting.iter().map(|(_, minutes)| minutes).sum();
    Ok(waiting
        .first()
        .map(|(latest, _)| json!({ "count": waiting.len(), "minutes": minutes, "latest_on": latest })))
}

/// Entries whose case the user may see; each visible case is recorded once as viewed.
pub(super) async fn visible_entries(
    user: &User,
    firm_id: i64,
    rows: Vec<EntryRow>,
    is_admin: bool,
) -> laravel::Result<Vec<Value>> {
    let mut entries = Vec::new();
    let mut viewed_cases = std::collections::BTreeSet::new();
    for row in rows {
        if !LegalCase::can_view_id(user.id, firm_id, Some(row.legal_case_id)).await? {
            continue;
        }
        if viewed_cases.insert(row.legal_case_id) {
            let case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
            SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
        }
        entries.push(entry_props(row, is_admin));
    }
    Ok(entries)
}

async fn visible_case_options(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = query!(
        "SELECT id, title FROM legal_cases WHERE firm_id = {firm_id} AND status IN ('active','suspended') ORDER BY title, id"
    )
    .select_as::<CaseOption>()
    .await?;
    let mut visible_cases = Vec::new();
    for case in cases {
        if LegalCase::can_view_id(user.id, firm_id, Some(case.id)).await? {
            visible_cases.push(case);
        }
    }
    Ok(visible_cases)
}

/// The case of a new entry must be given and visible to the user; it is recorded as viewed.
async fn entry_case_id(user: &User, firm_id: i64, legal_case_id: Option<&Value>) -> laravel::Result<i64> {
    let case_id = parse_optional_id(legal_case_id, "legal_case_id")?
        .ok_or_else(|| field_error("legal_case_id", "Selecione um processo."))?;
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_TIMESHEET).await?;
    Ok(case_id)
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
    require_entry_access(&user, ctx.firm.id).await?;
    let payload: EntryPayload = request.parse()?;
    let case_id = entry_case_id(&user, ctx.firm.id, payload.legal_case_id.as_ref()).await?;
    let entry = NewEntry::parse(
        case_id,
        raw_text(payload.worked_on.as_ref()),
        raw_text(payload.duration.as_ref()),
        raw_text(payload.description.as_ref()),
        payload.billable.as_ref(),
    )?;
    let firm_id = ctx.firm.id;
    db::transaction(async |_| create_entry(&user, firm_id, &entry).await).await?;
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
    db::transaction(async |_| update_entry(&user, firm_id, id, &request).await).await?;
    Ok(Redirect::to(INDEX))
}

/// `None` keeps the stored text: the form shows an unreadable one as an empty field, so an empty one is no change.
fn next_description(row: &EntryRow, typed: Option<&str>) -> laravel::Result<Option<String>> {
    if row.description.is_unreadable() && typed.is_none_or(|typed| typed.trim().is_empty()) {
        return Ok(None);
    }
    timesheets::encrypt_description(&parse_description(typed)?).map(Some)
}

async fn update_entry(user: &User, firm_id: i64, id: i64, request: &Request) -> laravel::Result<()> {
    let row = find_entry_for_update(firm_id, id).await?;
    let current_case = LegalCase::find_visible(user.id, firm_id, row.legal_case_id).await?;
    if row.member_id != user.id || !["rascunho", "enviado"].contains(&row.status.as_str()) {
        return Err(laravel::abort(403));
    }
    let payload: EntryPayload = request.parse()?;
    let case_id = parse_optional_id(payload.legal_case_id.as_ref(), "legal_case_id")?.unwrap_or(row.legal_case_id);
    record_entry_cases(user, firm_id, &row, case_id, &current_case).await?;
    let worked_on = parse_date(raw_text(payload.worked_on.as_ref()), "worked_on")?;
    let minutes = parse_minutes(raw_text(payload.duration.as_ref()))?;
    let encrypted = next_description(&row, raw_text(payload.description.as_ref()))?;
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
         description = COALESCE({encrypted}, description), billable = {billable}, updated_at = now()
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
}

/// Records a view of the current case and, when the entry moves, of the destination case.
async fn record_entry_cases(
    user: &User,
    firm_id: i64,
    row: &EntryRow,
    case_id: i64,
    current_case: &LegalCase,
) -> laravel::Result<()> {
    let destination_case = if case_id == row.legal_case_id {
        current_case.clone()
    } else {
        LegalCase::find_visible(user.id, firm_id, case_id).await?
    };
    SealedCaseView::record(user.id, current_case, SURFACE_TIMESHEET).await?;
    if case_id != row.legal_case_id {
        SealedCaseView::record(user.id, &destination_case, SURFACE_TIMESHEET).await?;
    }
    Ok(())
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

pub(super) fn entry_props(row: EntryRow, admin: bool) -> Value {
    let mut props = json!({
        "id": row.id,
        "legal_case_id": row.legal_case_id,
        "case_title": row.case_title,
        "worked_on": row.worked_on,
        "minutes": row.minutes,
        "description": shown(&row.description, "time_entries", row.id),
        "description_unreadable": row.description.is_unreadable(),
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

pub(super) async fn find_entry_for_update(firm_id: i64, id: i64) -> laravel::Result<EntryRow> {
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
