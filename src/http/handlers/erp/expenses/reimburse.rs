use laravel::auth::Authenticated;
use laravel::http::Request;
use laravel::prelude::*;

use super::list::{target_id, target_ids, valid_date};
use super::support::{ensure_exists, field_error, visible_case};
use super::{OpponentInput, OpponentTargets, PATH, ReimbursementInput, ReimbursementTargets};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::{case_expenses, finance};

pub(super) async fn reimbursement(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: ReimbursementTargets = request.parse()?;
    for id in target_ids(targets.expense_ids.as_ref()) {
        let expense = case_expenses::one(ctx.firm.id, id).await?;
        visible_case(
            &user,
            ctx.firm.id,
            expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
        )
        .await?;
    }
    let input: ReimbursementInput = request.parse()?;
    if !valid_date(&input.due_on) {
        return Err(field_error("due_on", "Informe uma data de vencimento válida."));
    }
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    case_expenses::request_reimbursement(ctx.firm.id, &input.expense_ids, &input.due_on, membership.id, user.id)
        .await?;
    Ok(Redirect::to(PATH).with("status", "Título de reembolso criado."))
}

pub(super) async fn opponent_reimbursement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let expense = case_expenses::one(ctx.firm.id, id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    let targets: OpponentTargets = request.parse()?;
    if let Some(account_id) = target_id(targets.account_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_accounts", account_id).await?;
    }
    let input: OpponentInput = request.parse()?;
    let amount = finance::parse_brl_cents(&input.amount_brl)
        .ok_or_else(|| field_error("amount_brl", "Informe um valor válido."))?;
    if !valid_date(&input.received_on) {
        return Err(field_error("received_on", "Informe uma data válida."));
    }
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    case_expenses::opponent_reimbursement(
        ctx.firm.id,
        id,
        input.account_id,
        amount,
        &input.received_on,
        membership.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "Reembolso da parte contrária registrado."))
}
