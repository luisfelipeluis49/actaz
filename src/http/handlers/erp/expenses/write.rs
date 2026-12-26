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
    check_expense_targets(&user, &ctx, &targets).await?;
    let input: ExpenseInput = request.parse()?;
    if input.legal_case_id != legal_case.id {
        return Err(laravel::abort(404));
    }
    let amount = check_new_expense(&input)?;
    let membership_id = active_membership_id(&user, &ctx).await?;
    case_expenses::create(
        ctx.firm.id,
        case_expenses::NewExpense {
            legal_case_id: input.legal_case_id,
            incurred_on: &input.incurred_on,
            amount_cents: amount,
            category_id: input.category_id,
            description: input.description.as_deref().unwrap_or_default(),
            supplier: input.supplier.as_deref(),
            reimbursable: input.reimbursable,
            funding_state: &input.funding_state,
            paid_on: input.paid_on.as_deref(),
            payment_account_id: input.payment_account_id,
            created_by: membership_id,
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
    authorize_existing_expense(&user, &ctx, id).await?;
    let targets: ExpenseTargets = request.parse()?;
    let case_id = target_id(targets.legal_case_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    visible_case(&user, ctx.firm.id, case_id).await?;
    check_expense_targets(&user, &ctx, &targets).await?;
    let input: ExpenseInput = request.parse()?;
    let amount = check_updated_expense(&input)?;
    let membership_id = active_membership_id(&user, &ctx).await?;
    case_expenses::update(
        ctx.firm.id,
        id,
        case_expenses::NewExpense {
            legal_case_id: input.legal_case_id,
            incurred_on: &input.incurred_on,
            amount_cents: amount,
            category_id: input.category_id,
            description: input.description.as_deref().unwrap_or_default(),
            supplier: input.supplier.as_deref(),
            reimbursable: input.reimbursable,
            funding_state: &input.funding_state,
            paid_on: input.paid_on.as_deref(),
            payment_account_id: input.payment_account_id,
            created_by: membership_id,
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
    let legal_case_id = authorize_existing_expense(&user, &ctx, id).await?;
    let input: CancelExpense = request.parse()?;
    let membership_id = active_membership_id(&user, &ctx).await?;
    case_expenses::cancel(ctx.firm.id, id, &input.reason, membership_id, user.id).await?;
    Ok(Redirect::to(format!("/erp/juridico/cases/{legal_case_id}/despesas")).with("status", "Despesa cancelada."))
}

/// Loads the expense, checks its case is visible to the user and that a finance manager
/// owns expenses that already have a payment entry. Returns the expense's case id.
async fn authorize_existing_expense(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<i64> {
    let existing = case_expenses::one(ctx.firm.id, id).await?;
    let case_id = existing.legal_case_id.ok_or_else(|| laravel::abort(404))?;
    visible_case(user, ctx.firm.id, case_id).await?;
    if case_expenses::has_active_payment_entry(ctx.firm.id, id).await? {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    }
    Ok(case_id)
}

/// The category must exist; choosing a payment account requires finance management.
async fn check_expense_targets(user: &User, ctx: &FirmContext, targets: &ExpenseTargets) -> laravel::Result<()> {
    if let Some(id) = target_id(targets.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(targets.payment_account_id.as_ref()) {
        user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    Ok(())
}

async fn active_membership_id(user: &User, ctx: &FirmContext) -> laravel::Result<i64> {
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    Ok(membership.id)
}

/// Validates a new expense and returns its positive amount in cents.
fn check_new_expense(input: &ExpenseInput) -> laravel::Result<i64> {
    let description = input.description.as_deref().unwrap_or_default().trim();
    if description.is_empty() {
        return Err(field_error("description", "Preencha este campo."));
    }
    let amount = finance::parse_brl_cents(&input.amount_brl);
    let invalid = !valid_date(&input.incurred_on)
        || input.paid_on.as_deref().is_some_and(|value| !valid_date(value))
        || description.chars().count() > 140
        || input
            .supplier
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 80);
    match amount {
        Some(value) if value > 0 && !invalid => Ok(value),
        _ => Err(field_error(
            "amount_brl",
            "Confira os dados da despesa e o valor em reais.",
        )),
    }
}

/// Validates an updated expense's amount and dates and returns the amount in cents.
fn check_updated_expense(input: &ExpenseInput) -> laravel::Result<i64> {
    let amount = finance::parse_brl_cents(&input.amount_brl)
        .ok_or_else(|| field_error("amount_brl", "Informe um valor válido."))?;
    if !valid_date(&input.incurred_on) || input.paid_on.as_deref().is_some_and(|value| !valid_date(value)) {
        return Err(field_error("incurred_on", "Informe uma data válida."));
    }
    Ok(amount)
}

#[laravel::input]
#[validate(authenticated)]
struct CancelExpense {
    reason: String,
}
