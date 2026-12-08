//! "Vencimentos" (#68, ADR 0067): firm obligations for documents and contracts, grouped by urgency, with the actions a
//! responsible member or a `vencimentos.gerir` holder needs. Spec: `docs/adr/0067-expiration-and-obligation-alerts.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::document_obligation::{KINDS, RECURRENCE_NONE};
use crate::models::{DocumentObligation, DocumentObligationPolicy, LegalCase, User};
use crate::services::document_obligations::{
    self as obligations, Closing, NewObligation, ObligationView, days_between, invalid, parse_lead_days,
};
use crate::services::follow_ups::sao_paulo_date;

const INDEX_PATH: &str = "/erp/juridico/vencimentos";
/// The page lists at most this many rows; the CSV export is the same set, in full.
const MAX_ROWS: usize = 500;

#[laravel::query]
#[derive(Serialize)]
pub struct ObligationFilters {
    /// Empty for every kind, otherwise one of `KINDS`.
    pub kind: Option<String>,
    /// `me`, `none`, or a user id.
    pub responsible: Option<String>,
    /// A case id, to show the obligations of one case.
    pub case: Option<String>,
    /// `aberta` (default) or `todas`.
    pub status: Option<String>,
    pub obligation: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ObligationInput {
    pub kind: String,
    pub title: String,
    pub notes: Option<String>,
    pub due_on: String,
    pub recurrence_kind: Option<String>,
    pub recurrence_interval_days: Option<String>,
    pub recurrence_ends_on: Option<String>,
    pub lead_days: Option<String>,
    pub legal_case_id: Option<String>,
    pub contact_id: Option<String>,
    pub vault_document_id: Option<String>,
    pub responsible_user_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ClosingInput {
    /// `cumprida`, `renovada` or `cancelada`.
    pub action: String,
    pub revision: String,
    pub reason: Option<String>,
    pub next_due_on: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SnoozeInput {
    pub revision: String,
    pub until: String,
    pub reason: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ReassignInput {
    pub revision: String,
    pub responsible_user_id: String,
}

#[derive(Serialize)]
pub struct ObligationRow {
    #[serde(flatten)]
    view: ObligationView,
    days_until: i64,
    /// `overdue`, `week`, `thirty` or `later` (closed rows are `closed`).
    group: &'static str,
    case_label: Option<String>,
    responsible_name: Option<String>,
    can_act: bool,
    can_reassign: bool,
}

#[derive(Serialize)]
struct Choice<'a> {
    value: &'a str,
    label: &'a str,
}

#[derive(Serialize)]
struct MemberOption {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    label: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ObligationFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentObligationPolicy::view_any, ctx.firm.id).await?;
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let can_manage = DocumentObligationPolicy::manage(&user, ctx.firm.id).await;

    let all_open_only = filters.status.as_deref() != Some("todas");
    let mut rows = Vec::new();
    for row in visible_rows(&user, ctx.firm.id).await? {
        if all_open_only && !row.is_open() {
            continue;
        }
        if let Some(kind) = filters.kind.as_deref().filter(|k| !k.is_empty())
            && row.kind != kind
        {
            continue;
        }
        if let Some(case) = filters.case.as_deref().filter(|c| !c.is_empty())
            && row.legal_case_id.map(|id| id.to_string()).as_deref() != Some(case)
        {
            continue;
        }
        if let Some(responsible) = filters.responsible.as_deref().filter(|r| !r.is_empty()) {
            let matches = match responsible {
                "me" => row.responsible_user_id == Some(user.id),
                "none" => row.responsible_user_id.is_none(),
                other => other.parse::<i64>().ok() == row.responsible_user_id,
            };
            if !matches {
                continue;
            }
        }
        rows.push(row);
    }
    let rows = rows_with_context(&user, ctx.firm.id, can_manage, today, rows).await?;
    let total = rows.len();
    let rows: Vec<ObligationRow> = rows.into_iter().take(MAX_ROWS).collect();

    let kinds: Vec<Choice<'static>> = KINDS
        .iter()
        .map(|kind| Choice {
            value: kind,
            label: obligations::kind_label(kind),
        })
        .collect();
    let members = members(ctx.firm.id).await?;
    let cases = case_options(&user, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Vencimentos/Index",
        props! {
            firm => ctx.firm,
            rows => rows,
            total => total,
            truncated => total > MAX_ROWS,
            filters => filters,
            kinds => kinds,
            members => members,
            cases => cases,
            can_manage => can_manage,
            today => today,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ObligationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentObligationPolicy::manage, ctx.firm.id).await?;

    let due_on = parse_date("due_on", &input.due_on, "Informe a data de vencimento.")?;
    let recurrence_kind = input
        .recurrence_kind
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or(RECURRENCE_NONE)
        .to_string();
    let interval = optional_number("recurrence_interval_days", input.recurrence_interval_days.as_deref())?;
    let ends_on = optional_date("recurrence_ends_on", input.recurrence_ends_on.as_deref())?;
    let lead_text = input
        .lead_days
        .as_deref()
        .filter(|v| !v.is_empty())
        .unwrap_or(crate::models::document_obligation::DEFAULT_LEAD_DAYS);
    let lead_days = parse_lead_days(lead_text).map_err(|message| invalid("lead_days", message))?;
    let legal_case_id = optional_id("legal_case_id", input.legal_case_id.as_deref())?;
    let contact_id = optional_id("contact_id", input.contact_id.as_deref())?;
    let vault_document_id = optional_id("vault_document_id", input.vault_document_id.as_deref())?;
    let responsible_user_id = optional_id("responsible_user_id", input.responsible_user_id.as_deref())?;

    // A case or document the user cannot see is a 404, never a field error that would confirm it exists.
    if let Some(case_id) = legal_case_id {
        LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    }
    if let Some(document_id) = vault_document_id
        && !obligations::document_visible_to(&user, ctx.firm.id, document_id).await?
    {
        return Err(laravel::abort(404));
    }

    let notes = input.notes.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let title = input.title.trim().to_string();
    let id = obligations::create(
        ctx.firm.id,
        user.id,
        NewObligation {
            kind: &input.kind,
            title: &title,
            notes,
            legal_case_id,
            contact_id,
            vault_document_id,
            due_on,
            recurrence_kind: &recurrence_kind,
            recurrence_interval_days: interval,
            recurrence_ends_on: ends_on,
            lead_days: &lead_days,
            responsible_user_id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("{INDEX_PATH}?obligation={id}")).with("status", "Vencimento cadastrado."))
}

pub async fn close(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ClosingInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    find_actionable(&user, ctx.firm.id, id).await?;
    let revision = parse_revision(&input.revision)?;
    let (closing, message) = match input.action.as_str() {
        "cumprida" => (Closing::Cumprida, "Vencimento marcado como cumprido."),
        "renovada" => (Closing::Renovada, "Vencimento renovado."),
        "cancelada" => (Closing::Cancelada, "Vencimento cancelado."),
        _ => return Err(invalid("action", "Escolha uma ação válida.")),
    };
    let next_due_on = optional_date("next_due_on", input.next_due_on.as_deref())?;
    obligations::close(
        ctx.firm.id,
        user.id,
        id,
        revision,
        closing,
        input.reason.as_deref(),
        next_due_on,
    )
    .await?;
    Ok(Redirect::to(INDEX_PATH).with("status", message))
}

pub async fn snooze(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<SnoozeInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    find_actionable(&user, ctx.firm.id, id).await?;
    let revision = parse_revision(&input.revision)?;
    let until = parse_date("until", &input.until, "Informe até quando adiar.")?;
    obligations::snooze(ctx.firm.id, user.id, id, revision, until, &input.reason).await?;
    Ok(Redirect::to(INDEX_PATH).with("status", "Alertas adiados."))
}

pub async fn reassign(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ReassignInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentObligationPolicy::manage, ctx.firm.id).await?;
    find_visible(&user, ctx.firm.id, id).await?;
    let revision = parse_revision(&input.revision)?;
    let responsible = optional_id("responsible_user_id", Some(&input.responsible_user_id))?
        .ok_or_else(|| invalid("responsible_user_id", "Escolha um responsável."))?;
    obligations::reassign(ctx.firm.id, user.id, id, revision, responsible).await?;
    Ok(Redirect::to(INDEX_PATH).with("status", "Responsável alterado."))
}

pub async fn export(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ObligationFilters>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DocumentObligationPolicy::view_any, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let can_manage = DocumentObligationPolicy::manage(&user, ctx.firm.id).await;
    let all_open_only = filters.status.as_deref() != Some("todas");
    let rows: Vec<ObligationView> = visible_rows(&user, ctx.firm.id)
        .await?
        .into_iter()
        .filter(|row| !all_open_only || row.is_open())
        .collect();
    let rows = rows_with_context(&user, ctx.firm.id, can_manage, today, rows).await?;

    let mut csv = String::from("id,tipo,titulo,vencimento,status,responsavel,processo,observacoes\n");
    for row in &rows {
        let cells = [
            row.view.id.to_string(),
            row.view.kind_label.to_string(),
            row.view.title.clone(),
            format_date(row.view.due_on),
            row.view.status.clone(),
            row.responsible_name.clone().unwrap_or_default(),
            row.case_label.clone().unwrap_or_default(),
            row.view.notes.clone().unwrap_or_default(),
        ];
        let line: Vec<String> = cells
            .iter()
            .map(|cell| crate::services::export_guard::csv_cell(cell))
            .collect();
        csv.push_str(&line.join(","));
        csv.push('\n');
    }
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "vencimentos_csv", rows.len()).await?;
    Ok(Response::new(csv)
        .with_header("content-type", "text/csv; charset=utf-8")
        .with_header("content-disposition", "attachment; filename=\"vencimentos.csv\"")
        .with_header("cache-control", "private, no-store"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------------------------------

/// The rows this user may see, decrypted. Visibility is applied by the service (case and document rules).
async fn visible_rows(user: &User, firm_id: i64) -> laravel::Result<Vec<ObligationView>> {
    obligations::views_for(user, firm_id).await
}

async fn rows_with_context(
    user: &User,
    firm_id: i64,
    can_manage: bool,
    today: civil::Date,
    rows: Vec<ObligationView>,
) -> laravel::Result<Vec<ObligationRow>> {
    let names: HashMap<i64, String> = members(firm_id)
        .await?
        .into_iter()
        .map(|member| (member.id, member.name))
        .collect();
    let cases: HashMap<i64, String> = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?
        .into_iter()
        .map(|case| (case.id, case.text().title))
        .collect();

    let mut out: Vec<ObligationRow> = rows
        .into_iter()
        .map(|view| {
            let days_until = days_between(today, view.due_on);
            let group = if !view.is_open() {
                "closed"
            } else if days_until < 0 {
                "overdue"
            } else if days_until <= 7 {
                "week"
            } else if days_until <= 30 {
                "thirty"
            } else {
                "later"
            };
            let can_act = can_manage || view.responsible_user_id == Some(user.id);
            ObligationRow {
                case_label: view.legal_case_id.and_then(|id| cases.get(&id).cloned()),
                responsible_name: view.responsible_user_id.and_then(|id| names.get(&id).cloned()),
                can_act: can_act && view.is_open(),
                can_reassign: can_manage && view.is_open(),
                days_until,
                group,
                view,
            }
        })
        .collect();
    out.sort_by_key(|row| (row.group == "closed", row.view.due_on, row.view.id));
    Ok(out)
}

/// The row if this user may see it (404 otherwise, so a hidden item never reveals that it exists).
async fn find_visible(user: &User, firm_id: i64, id: i64) -> laravel::Result<DocumentObligation> {
    let row = DocumentObligation::query()
        .filter(DocumentObligation::firm_id.eq(firm_id) & DocumentObligation::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let visible = obligations::visible_to(user, firm_id)
        .await?
        .iter()
        .any(|candidate| candidate.id == row.id);
    if !visible {
        return Err(laravel::abort(404));
    }
    Ok(row)
}

/// The row if this user may act on it: `vencimentos.gerir` or the responsible member. Otherwise 403 (after the 404
/// check, so a hidden row still gives 404).
async fn find_actionable(user: &User, firm_id: i64, id: i64) -> laravel::Result<DocumentObligation> {
    let row = find_visible(user, firm_id, id).await?;
    if DocumentObligationPolicy::manage(user, firm_id).await || row.responsible_user_id == Some(user.id) {
        return Ok(row);
    }
    Err(laravel::abort(403))
}

async fn members(firm_id: i64) -> laravel::Result<Vec<MemberOption>> {
    let rows = laravel::db::query!(
        "SELECT member.user_id, users.name FROM firm_user AS member
            JOIN users ON users.id = member.user_id
            WHERE member.firm_id = {firm_id} AND member.active AND member.status = 'ativo'
                AND member.removed_at IS NULL
            ORDER BY users.name"
    )
    .select_as::<(i64, String)>()
    .await?;
    Ok(rows.into_iter().map(|(id, name)| MemberOption { id, name }).collect())
}

async fn case_options(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let cases = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::visible_to(user.id, firm_id))
        .order_by(LegalCase::id.desc())
        .limit(200)
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .map(|case| CaseOption {
            id: case.id,
            label: case.text().title,
        })
        .collect())
}

fn format_date(date: civil::Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

fn parse_date(field: &str, value: &str, message: &str) -> laravel::Result<civil::Date> {
    value.trim().parse::<civil::Date>().map_err(|_| invalid(field, message))
}

fn optional_date(field: &str, value: Option<&str>) -> laravel::Result<Option<civil::Date>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => parse_date(field, text, "Informe uma data válida.").map(Some),
    }
}

fn optional_id(field: &str, value: Option<&str>) -> laravel::Result<Option<i64>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| invalid(field, "Selecione uma opção válida.")),
    }
}

fn optional_number(field: &str, value: Option<&str>) -> laravel::Result<Option<i32>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i32>()
            .map(Some)
            .map_err(|_| invalid(field, "Informe um número inteiro.")),
    }
}

fn parse_revision(value: &str) -> laravel::Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(409, "Recarregue a página e tente novamente."))
}
