use laravel::auth::Authenticated;
use laravel::http::Request;
use laravel::inertia;
use laravel::inertia::{Page, props};
use laravel::prelude::*;
use serde_json::Value;

use super::ExpenseFilterTargets;
use super::support::{ensure_exists, field_error, visible_case};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, FinancePolicy, User};
use crate::services::{case_expenses, finance};

pub(super) async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let raw: ExpenseFilterTargets = request.query().await?;
    let case_id = target_id(raw.case_id.as_ref());
    if raw_target_is_present(raw.case_id.as_ref()) && case_id.is_none() {
        return Err(field_error("case_id", "Informe um processo válido."));
    }
    let page = target_id(raw.page.as_ref()).unwrap_or(1).clamp(1, i64::from(u32::MAX)) as u32;
    if raw_target_is_present(raw.page.as_ref()) && target_id(raw.page.as_ref()).is_none() {
        return Err(field_error("page", "Informe uma página válida."));
    }
    if let Some(case_id) = case_id {
        user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
        let legal_case = visible_case(&user, ctx.firm.id, case_id).await?;
        let contact_id = resolve_contact_filter(&raw, ctx.firm.id).await?;
        let (status, funding) = validate_filters(&raw)?;
        return render(
            &user,
            &ctx,
            Some(legal_case.id),
            contact_id,
            status.as_deref(),
            funding.as_deref(),
            page,
        )
        .await;
    }
    let contact_id = resolve_contact_filter(&raw, ctx.firm.id).await?;
    let (status, funding) = validate_filters(&raw)?;
    render(
        &user,
        &ctx,
        None,
        contact_id,
        status.as_deref(),
        funding.as_deref(),
        page,
    )
    .await
}

pub(super) async fn case_index(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let legal_case = visible_case(&user, ctx.firm.id, id).await?;
    render(&user, &ctx, Some(legal_case.id), None, None, None, 1).await
}

pub(super) async fn render(
    user: &User,
    ctx: &FirmContext,
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<&str>,
    funding_state: Option<&str>,
    page: u32,
) -> laravel::Result<Page> {
    let mut expense_page =
        case_expenses::list(ctx.firm.id, user.id, case_id, contact_id, status, funding_state, page).await?;
    for expense in &mut expense_page.items {
        expense.receipts = case_expenses::receipts(ctx.firm.id, expense.id).await?;
    }
    let can_manage = FinancePolicy::manage(user, ctx.firm.id).await;
    let can_log = CaseExpensePolicy::log(user, ctx.firm.id).await;
    let accounts = if can_manage {
        finance::accounts(ctx.firm.id).await?
    } else {
        Vec::new()
    };
    let categories = finance::categories(ctx.firm.id)
        .await?
        .into_iter()
        .filter(|category| category.nature == "despesa" && category.active)
        .collect::<Vec<_>>();
    Ok(inertia::render(
        "Erp/Finance/Expenses",
        props! {
            firm => ctx.firm.clone(),
            expenses => expense_page.items,
            page => expense_page.page,
            per_page => expense_page.per_page,
            total => expense_page.total,
            total_cents => expense_page.total_cents,
            accounts => accounts,
            categories => categories,
            case_id => case_id,
            contact_id => contact_id,
            can_manage => can_manage,
            can_log => can_log,
            is_case_context => case_id.is_some(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn resolve_contact_filter(raw: &ExpenseFilterTargets, firm_id: i64) -> laravel::Result<Option<i64>> {
    let contact_id = target_id(raw.contact_id.as_ref());
    if raw_target_is_present(raw.contact_id.as_ref()) && contact_id.is_none() {
        return Err(field_error("contact_id", "Informe um cliente válido."));
    }
    if let Some(contact_id) = contact_id {
        ensure_exists(firm_id, "contacts", contact_id).await?;
    }
    Ok(contact_id)
}

pub(super) fn validate_filters(raw: &ExpenseFilterTargets) -> laravel::Result<(Option<String>, Option<String>)> {
    let status = filter_text(raw.status.as_ref(), "status")?;
    let funding = filter_text(raw.funding_state.as_ref(), "funding_state")?;
    if status
        .as_deref()
        .is_some_and(|value| !["registrada", "em_reembolso", "reembolsada", "cancelada"].contains(&value))
    {
        return Err(field_error("status", "Selecione uma situação válida."));
    }
    if funding.as_deref().is_some_and(|value| {
        ![
            "paga_pelo_cliente",
            "adiantada_escritorio_pendente",
            "adiantada_escritorio_ja_reembolsada",
        ]
        .contains(&value)
    }) {
        return Err(field_error("funding_state", "Selecione um custeio válido."));
    }
    Ok((status, funding))
}

pub(super) fn filter_text(value: Option<&Value>, field: &str) -> laravel::Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(field_error(field, "Informe um filtro válido.")),
    }
}

pub(super) fn raw_target_is_present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
}

pub(super) fn target_id(value: Option<&Value>) -> Option<i64> {
    value?.as_i64().or_else(|| value?.as_str()?.parse().ok())
}

pub(super) fn target_ids(value: Option<&Value>) -> Vec<i64> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
        .collect()
}

pub(super) fn valid_date(value: &str) -> bool {
    value.parse::<laravel::time::civil::Date>().is_ok()
}
