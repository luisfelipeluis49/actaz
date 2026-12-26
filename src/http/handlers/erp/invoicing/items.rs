use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_expenses, invoicing};
use crate::support::lenient_encrypted::NotThePlaceholder;
use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

use super::{field_error, value_i64};

#[laravel::input]
#[validate(authenticated)]
struct TimeItemInput {
    time_entry_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct ExpenseItemInput {
    expense_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct ManualItemInput {
    description: String,
    amount_brl: String,
}

pub(super) async fn add_time_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let client_id = db::query!(
        "SELECT client_contact_id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let input: TimeItemInput = request.parse()?;
    let entry_id = input
        .time_entry_id
        .as_ref()
        .and_then(value_i64)
        .ok_or_else(|| field_error("time_entry_id", "Selecione uma atividade."))?;
    let entry = db::query!("SELECT te.legal_case_id,lc.contact_id FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id WHERE te.firm_id={ctx.firm.id} AND te.id={entry_id}")
        .select_one_as::<(i64, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if entry.1 != Some(client_id) {
        return Err(laravel::abort(404));
    }
    let case = LegalCase::find_visible(user.id, ctx.firm.id, entry.0).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    invoicing::add_time_entry(ctx.firm.id, id, entry_id, user.id).await?;
    Ok(Redirect::back())
}

pub(super) async fn add_expense_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let client_id = db::query!(
        "SELECT client_contact_id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let input: ExpenseItemInput = request.parse()?;
    let expense_id = input
        .expense_id
        .as_ref()
        .and_then(value_i64)
        .ok_or_else(|| field_error("expense_id", "Selecione uma despesa reembolsável."))?;
    let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
    let case_id = expense.legal_case_id.ok_or_else(|| laravel::abort(404))?;
    if expense.contact_id != Some(client_id) || !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
        return Err(laravel::abort(404));
    }
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    invoicing::add_case_expense(ctx.firm.id, id, expense_id, user.id).await?;
    Ok(Redirect::back())
}

pub(super) async fn add_manual_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: ManualItemInput = request.parse()?;
    invoicing::add_manual_item(ctx.firm.id, id, &input.description, &input.amount_brl, user.id).await?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemTextForm {
    /// Empty brings the generic text back.
    #[validate(max_length(300), NotThePlaceholder)]
    text: Option<String>,
}

/// What the client reads of one activity.
pub(super) async fn update_item_text(
    Authenticated(user): Authenticated<User>,
    Params((id, item_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let case_id = invoicing::time_item_case(ctx.firm.id, id, item_id).await?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    let form: ItemTextForm = request.validate().await?;
    invoicing::set_item_text(ctx.firm.id, (id, item_id), form.text.as_deref(), user.id).await?;
    Ok(Redirect::back())
}

pub(super) async fn remove_draft_item(
    Authenticated(user): Authenticated<User>,
    Params((id, item_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let item = db::query!(
        "SELECT ii.kind,COALESCE(te.legal_case_id,ii.legal_case_id_snapshot,e.legal_case_id) FROM invoice_items ii
        LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
        LEFT JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
        WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} AND ii.id={item_id}"
    )
    .select_one_as::<(String, Option<i64>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if item.0 != "manual" {
        let case_id = item.1.ok_or_else(|| laravel::abort(404))?;
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            return Err(laravel::abort(404));
        }
    } else {
        user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    }
    invoicing::remove_draft_item(ctx.firm.id, id, item_id, user.id).await?;
    Ok(Redirect::back())
}

pub(super) async fn refresh_expense_item(
    Authenticated(user): Authenticated<User>,
    Params((id, item_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    invoicing::refresh_case_expense_item(ctx.firm.id, id, item_id, user.id).await?;
    Ok(Redirect::back())
}
