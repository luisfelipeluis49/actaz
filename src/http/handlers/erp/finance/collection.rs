use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::time::civil::Date;
use serde_json::{Value, json};
use std::{collections::BTreeMap, str::FromStr};

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::{crm_funnel::field_error, finance, finance_collection};

#[laravel::query]
struct CashFlowFilters {
    from: Option<String>,
    until: Option<String>,
    grouping: Option<String>,
    account_id: Option<i64>,
}

#[laravel::query]
struct CashFlowTargets {
    from: Option<Value>,
    until: Option<Value>,
    grouping: Option<Value>,
    account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct EconomicIndexInput {
    id: Option<i64>,
    series: String,
    month: String,
    rate_ppm: String,
}

#[laravel::input]
#[validate(authenticated)]
struct EconomicIndexTarget {
    id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleChargeInput {
    multa_bps: i32,
    encargos_mode: String,
    contratual_monthly_bps: Option<i32>,
    confirm_warning: bool,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleRemindersInput {
    offsets: Vec<i16>,
    channels: Vec<String>,
    timezone: String,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct CollectionReminderSettingsInput {
    auto_send: bool,
}

#[laravel::query]
struct ChargePreviewQuery {
    paid_on: Option<String>,
    principal_cents: Option<String>,
}

pub(super) async fn cash_flow_index(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let raw: CashFlowTargets = request.query().await?;
    let account_id = target_id(raw.account_id.as_ref());
    if let Some(id) = account_id {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let filters = request.query::<CashFlowFilters>().await?;
    let (from, until) = validate_cash_flow_range(filters.from, filters.until)?;
    let grouping = filters
        .grouping
        .as_deref()
        .filter(|g| matches!(*g, "day" | "week" | "month"))
        .unwrap_or("day");
    let rows = finance_collection::cash_flow(ctx.firm.id, &from, &until, grouping, account_id).await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let start = finance_collection::starting_balance(ctx.firm.id, &from, account_id).await?;
    Ok(inertia::render(
        "Erp/Finance/CashFlow",
        props! { firm => ctx.firm, rows, accounts, starting_balance_cents => start.to_string(),
        filters => json!({"from":from,"until":until,"grouping":grouping,"account_id":account_id}) },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// Fluxo-de-caixa CSV: a header line followed by one line per bucket.
fn cash_flow_csv(rows: Vec<finance_collection::CashFlowRow>) -> String {
    let mut csv = vec!["periodo,bucket,realizado_entrada_centavos,realizado_saida_centavos,projetado_entrada_centavos,projetado_saida_centavos,despesa_pessoal_centavos,saldo_corrente_centavos".to_owned()];
    csv.extend(rows.into_iter().map(|row| {
        format!(
            "{},{},{},{},{},{},{},{}",
            csv_text_cell(&row.period),
            csv_text_cell(&row.bucket),
            row.realized_in_cents,
            row.realized_out_cents,
            row.projected_in_cents,
            row.projected_out_cents,
            row.personal_expense_cents,
            row.running_balance_cents
        )
    }));
    csv.join("\r\n") + "\r\n"
}

pub(super) async fn export_cash_flow(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let raw: CashFlowTargets = request.query().await?;
    let account_id = target_id(raw.account_id.as_ref());
    if let Some(id) = account_id {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let filters = request.query::<CashFlowFilters>().await?;
    let (from, until) = validate_cash_flow_range(filters.from, filters.until)?;
    let grouping = filters
        .grouping
        .as_deref()
        .filter(|g| matches!(*g, "day" | "week" | "month"))
        .unwrap_or("day");
    let rows = finance_collection::cash_flow(ctx.firm.id, &from, &until, grouping, account_id).await?;
    let row_count = rows.len();
    let body = cash_flow_csv(rows);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "finance_cash_flow_csv", row_count).await?;
    Ok(Download::new("fluxo-de-caixa.csv", body.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

pub(super) async fn aging_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let mut rows = finance_collection::aging(ctx.firm.id, today).await?;
    let mut totals = BTreeMap::<String, i128>::new();
    for row in &mut rows {
        *totals.entry(row.bucket.clone()).or_default() += row.outstanding_cents.parse::<i128>().unwrap_or(0);
        if let Some(case_id) = row.legal_case_id {
            if let Some(reference) = visible_case_reference(&user, ctx.firm.id, case_id).await? {
                row.case_reference = Some(reference);
            } else {
                row.description = "Processo restrito".into();
                row.case_reference = Some("Processo restrito".into());
                row.client_name = Some("Processo restrito".into());
                row.title_id = None;
                row.contact_id = None;
                row.legal_case_id = None;
            }
        }
    }
    let totals: BTreeMap<String, String> = totals
        .into_iter()
        .map(|(bucket, total)| (bucket, total.to_string()))
        .collect();
    Ok(inertia::render(
        "Erp/Finance/Aging",
        props! { firm => ctx.firm, rows, totals, today => today.to_string() },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn economic_indices_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let can_manage = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let indices = finance_collection::indices(ctx.firm.id).await?;
    Ok(inertia::render(
        "Erp/Finance/Indices",
        props! { firm => ctx.firm, indices, can_manage,
        bacen_notice => "Importação da série Bacen SGS prevista para M7." },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn save_economic_index(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let target: EconomicIndexTarget = request.parse()?;
    if let Some(id) = target_id(target.id.as_ref()) {
        ensure_exists(ctx.firm.id, "economic_indices", id).await?;
    }
    let input: EconomicIndexInput = request.parse()?;
    let rate_ppm = input
        .rate_ppm
        .parse::<i64>()
        .map_err(|_| field_error("rate_ppm", "Informe uma taxa inteira válida."))?;
    finance_collection::save_index(ctx.firm.id, input.id, &input.series, &input.month, rate_ppm, user.id).await?;
    Ok(Redirect::to("/erp/financeiro/indices"))
}

pub(super) async fn save_title_charges(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let input: TitleChargeInput = request.parse()?;
    finance_collection::save_charges(
        ctx.firm.id,
        id,
        input.multa_bps,
        &input.encargos_mode,
        input.contratual_monthly_bps,
        input.confirm_warning,
        user.id,
    )
    .await?;
    Ok(Redirect::to("/erp/financeiro/titulos?kind=receber"))
}

pub(super) async fn save_title_reminders(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let input: TitleRemindersInput = request.parse()?;
    finance_collection::save_reminders(
        ctx.firm.id,
        id,
        &input.offsets,
        &input.channels,
        &input.timezone,
        user.id,
    )
    .await?;
    Ok(Redirect::to("/erp/financeiro/titulos?kind=receber"))
}

pub(super) async fn update_reminder_settings(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CollectionReminderSettingsInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    finance_collection::set_auto_send(ctx.firm.id, input.auto_send, user.id).await?;
    Ok(Redirect::to("/erp/financeiro/titulos?kind=receber"))
}

pub(super) async fn preview_title_charges(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let query = request.query::<ChargePreviewQuery>().await?;
    let Some(principal_cents) = query.principal_cents.and_then(|value| value.parse::<i64>().ok()) else {
        return Err(field_error("principal_brl", "Informe o valor principal."));
    };
    let paid_on = query
        .paid_on
        .ok_or_else(|| field_error("paid_on", "Informe a data de pagamento."))?;
    let paid_on = Date::from_str(&paid_on).map_err(|_| field_error("paid_on", "Informe uma data válida."))?;
    let preview = finance_collection::charge_preview_for_title(ctx.firm.id, id, principal_cents, paid_on).await?;
    Ok(Json(preview)
        .with_headers([("cache-control", "private, no-store")])
        .into_response())
}

fn validate_cash_flow_range(from: Option<String>, until: Option<String>) -> laravel::Result<(String, String)> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let lower = today
        .checked_add((-12).months())
        .map_err(|_| field_error("from", "Intervalo inválido."))?;
    let upper = today
        .checked_add(12.months())
        .map_err(|_| field_error("until", "Intervalo inválido."))?;
    let from = from.unwrap_or_else(|| today.checked_sub(30.days()).unwrap_or(today).to_string());
    let until = until.unwrap_or_else(|| today.checked_add(90.days()).unwrap_or(today).to_string());
    let parsed_from = Date::from_str(&from).map_err(|_| field_error("from", "Informe uma data válida."))?;
    let parsed_until = Date::from_str(&until).map_err(|_| field_error("until", "Informe uma data válida."))?;
    if parsed_from < lower
        || parsed_until > upper
        || parsed_from > parsed_until
        || !matches!(from.len(), 10)
        || from.len() != until.len()
    {
        return Err(field_error(
            "from",
            "Use um intervalo de até 12 meses antes e depois da data atual.",
        ));
    }
    Ok((from, until))
}
