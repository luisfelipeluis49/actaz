use laravel::auth::Authenticated;
use laravel::http::Request;
use laravel::prelude::*;

use super::list::{target_id, valid_date};
use super::support::{ensure_exists, field_error, visible_case};
use super::{ExpenseInput, ExpenseTargets};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, FinancePolicy, FirmUser, User};
use crate::services::{case_expenses, finance};

pub(super) async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let targets: ExpenseTargets = request.parse()?;
    let case_id = target_id(targets.legal_case_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    let legal_case = visible_case(&user, ctx.firm.id, case_id).await?;
    if let Some(id) = target_id(targets.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(targets.payment_account_id.as_ref()) {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let input: ExpenseInput = request.parse()?;
    if input.legal_case_id != legal_case.id {
        return Err(laravel::abort(404));
    }
    let amount = finance::parse_brl_cents(&input.amount_brl);
    if amount.is_none_or(|value| value <= 0)
        || !valid_date(&input.incurred_on)
        || input.paid_on.as_deref().is_some_and(|value| !valid_date(value))
        || input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .supplier
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 80)
    {
        return Err(field_error(
            "amount_brl",
            "Confira os dados da despesa e o valor em reais.",
        ));
    }
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    case_expenses::create(
        ctx.firm.id,
        case_expenses::NewExpense {
            legal_case_id: input.legal_case_id,
            incurred_on: &input.incurred_on,
            amount_cents: amount.unwrap(),
            category_id: input.category_id,
            description: &input.description,
            supplier: input.supplier.as_deref(),
            reimbursable: input.reimbursable,
            funding_state: &input.funding_state,
            paid_on: input.paid_on.as_deref(),
            payment_account_id: input.payment_account_id,
            created_by: membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(
        Redirect::to(format!("/erp/juridico/cases/{}/despesas", input.legal_case_id))
            .with("status", "Despesa registrada."),
    )
}

pub(super) async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let existing = case_expenses::one(ctx.firm.id, id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        existing.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    if case_expenses::has_active_payment_entry(ctx.firm.id, id).await? {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    }
    let targets: ExpenseTargets = request.parse()?;
    let case_id = target_id(targets.legal_case_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    visible_case(&user, ctx.firm.id, case_id).await?;
    if let Some(id) = target_id(targets.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(targets.payment_account_id.as_ref()) {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let input: ExpenseInput = request.parse()?;
    let amount = finance::parse_brl_cents(&input.amount_brl)
        .ok_or_else(|| field_error("amount_brl", "Informe um valor válido."))?;
    if !valid_date(&input.incurred_on) || input.paid_on.as_deref().is_some_and(|value| !valid_date(value)) {
        return Err(field_error("incurred_on", "Informe uma data válida."));
    }
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    case_expenses::update(
        ctx.firm.id,
        id,
        case_expenses::NewExpense {
            legal_case_id: input.legal_case_id,
            incurred_on: &input.incurred_on,
            amount_cents: amount,
            category_id: input.category_id,
            description: &input.description,
            supplier: input.supplier.as_deref(),
            reimbursable: input.reimbursable,
            funding_state: &input.funding_state,
            paid_on: input.paid_on.as_deref(),
            payment_account_id: input.payment_account_id,
            created_by: membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(
        Redirect::to(format!("/erp/juridico/cases/{}/despesas", input.legal_case_id))
            .with("status", "Despesa atualizada."),
    )
}

pub(super) async fn cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let existing = case_expenses::one(ctx.firm.id, id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        existing.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    if case_expenses::has_active_payment_entry(ctx.firm.id, id).await? {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    }
    let input: CancelExpense = request.parse()?;
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    case_expenses::cancel(ctx.firm.id, id, &input.reason, membership.id, user.id).await?;
    Ok(Redirect::to(format!(
        "/erp/juridico/cases/{}/despesas",
        existing.legal_case_id.ok_or_else(|| laravel::abort(404))?
    ))
    .with("status", "Despesa cancelada."))
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct CancelExpense {
    reason: String,
}
