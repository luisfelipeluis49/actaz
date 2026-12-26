//! The two answers to a refund of the other party that was undone after the client was charged (#519, ADR 0099).
use laravel::auth::Authenticated;
use laravel::http::Request;
use laravel::prelude::*;

use super::support::{field_error, visible_case};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::case_expenses::{self, ShownDifference};

/// Where the difference is listed.
const LIST: &str = "/erp/financeiro/faturamento";

#[laravel::input]
#[validate(authenticated)]
pub(super) struct DifferenceInput {
    /// As the page showed it.
    #[validate(required)]
    amount_cents: String,
    /// Only for the receivable.
    due_on: Option<String>,
}

async fn shown_difference(user: &User, expense_id: i64, input: &DifferenceInput) -> laravel::Result<ShownDifference> {
    let firm_id = FirmContext::resolve_for_user(user).await?.firm.id;
    let member = FirmUser::active_in_firm(user.id, firm_id).await?;
    let amount_cents = input.amount_cents.parse();
    Ok(ShownDifference {
        firm_id,
        expense_id,
        amount_cents: amount_cents.map_err(|_| field_error("amount_cents", "Informe um valor válido."))?,
        membership_id: member.ok_or_else(|| laravel::abort(403))?.id,
        actor_id: user.id,
    })
}

/// An expense that this person may not see answers 404, whatever the form says.
async fn ensure_visible(user: &User, expense_id: i64) -> laravel::Result<()> {
    let firm_id = FirmContext::resolve_for_user(user).await?.firm.id;
    user.authorize(FinancePolicy::manage, firm_id).await?;
    let expense = case_expenses::one(firm_id, expense_id).await?;
    let case_id = expense.legal_case_id.ok_or_else(|| laravel::abort(404))?;
    visible_case(user, firm_id, case_id).await.map(|_| ())
}

pub(super) async fn bill(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    ensure_visible(&user, id).await?;
    let input: DifferenceInput = request.validate().await?;
    let shown = shown_difference(&user, id, &input).await?;
    case_expenses::bill_difference(&shown, input.due_on.as_deref().unwrap_or_default()).await?;
    Ok(Redirect::to(LIST).with("status", "Conta a receber da diferença criada."))
}

pub(super) async fn give_up(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    ensure_visible(&user, id).await?;
    let input: DifferenceInput = request.validate().await?;
    let shown = shown_difference(&user, id, &input).await?;
    case_expenses::give_up_difference(&shown).await?;
    Ok(Redirect::to(LIST).with("status", "A diferença não será cobrada."))
}
