use laravel::auth::Authenticated;
use serde_json::Value;

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::{crm_funnel::field_error, finance};

#[laravel::input]
#[validate(authenticated)]
struct EntryInput {
    account_id: i64,
    category_id: i64,
    #[validate(required, max_length(40))]
    amount_brl: String,
    direction: String,
    occurred_on: String,
    competence_month: String,
    #[validate(required, max_length(140))]
    description: String,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    /// Money out on an income category: the person confirms that it gives income back.
    #[serde(default)]
    income_refund: bool,
    /// The closed month that this entry corrects.
    corrects_month: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct EntryTargets {
    account_id: Option<Value>,
    category_id: Option<Value>,
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
}

/// Checks the optional ids of a new entry; returns the linked case when it is visible to the user.
async fn check_entry_targets(user: &User, firm_id: i64, targets: EntryTargets) -> laravel::Result<Option<LegalCase>> {
    let EntryTargets {
        account_id,
        category_id,
        contact_id,
        legal_case_id,
    } = targets;
    if let Some(id) = target_id(account_id.as_ref()) {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    if let Some(id) = target_id(category_id.as_ref()) {
        ensure_exists(firm_id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(contact_id.as_ref()) {
        ensure_exists(firm_id, "contacts", id).await?;
    }
    let Some(id) = target_id(legal_case_id.as_ref()) else {
        return Ok(None);
    };
    let legal_case = LegalCase::find_visible(user.id, firm_id, id).await?;
    if !LegalCasePolicy::view(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    Ok(Some(legal_case))
}

/// Validates the entry fields and returns the positive amount in cents.
fn check_entry_input(input: &EntryInput) -> laravel::Result<i64> {
    let amount_cents = finance::parse_brl_cents(&input.amount_brl).filter(|amount| *amount > 0);
    let valid = ["entrada", "saida"].contains(&input.direction.as_str())
        && valid_date(&input.occurred_on)
        && valid_competence_month(&input.competence_month);
    match amount_cents {
        Some(amount) if valid => Ok(amount),
        _ => Err(field_error(
            "amount_brl",
            "Informe um valor em reais no formato brasileiro e datas válidas.",
        )),
    }
}

fn corrected_month(input: &EntryInput) -> laravel::Result<Option<&str>> {
    let month = input.corrects_month.as_deref().filter(|month| !month.is_empty());
    if month.is_some_and(|month| !valid_competence_month(month)) {
        return Err(field_error("corrects_month", "Escolha um mês válido."));
    }
    Ok(month)
}

pub(super) async fn create_entry(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let targets: EntryTargets = request.parse()?;
    let visible_case = check_entry_targets(&user, firm_id, targets).await?;
    let input: EntryInput = request.validate().await?;
    let amount_cents = check_entry_input(&input)?;
    if let Some(legal_case) = visible_case {
        SealedCaseView::record(user.id, &legal_case, "finance_entry_link").await?;
    }
    finance::create_manual_entry(
        firm_id,
        finance::NewEntry {
            account_id: input.account_id,
            category_id: input.category_id,
            amount_cents,
            direction: &input.direction,
            occurred_on: &input.occurred_on,
            competence_month: &input.competence_month,
            description: input.description.trim(),
            contact_id: input.contact_id,
            legal_case_id: input.legal_case_id,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
        finance::ManualEntry {
            income_refund: input.income_refund,
            corrects_month: corrected_month(&input)?,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct ReversalInput {
    #[validate(required, max_length(160))]
    reason: String,
    occurred_on: String,
}

pub(super) async fn reverse_entry(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_entries", id).await?;
    let input: ReversalInput = request.validate().await?;
    if !valid_date(&input.occurred_on) {
        return Err(field_error("occurred_on", "Informe uma data válida."));
    }
    finance::reverse_entry(
        ctx.firm.id,
        id,
        input.reason.trim(),
        ctx.membership.id,
        user.id,
        &input.occurred_on,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct TransferInput {
    from_account_id: i64,
    to_account_id: i64,
    #[validate(required, max_length(40))]
    amount_brl: String,
    occurred_on: String,
    competence_month: String,
    #[validate(required, max_length(140))]
    description: String,
}

#[laravel::input]
#[validate(authenticated)]
struct TransferTargets {
    from_account_id: Option<Value>,
    to_account_id: Option<Value>,
}

/// Validates a transfer (two different accounts, positive amount, valid dates) and returns the amount in cents.
fn check_transfer_input(input: &TransferInput) -> laravel::Result<i64> {
    let amount_cents = finance::parse_brl_cents(&input.amount_brl).filter(|amount| *amount > 0);
    match amount_cents {
        Some(amount)
            if input.from_account_id != input.to_account_id
                && valid_date(&input.occurred_on)
                && valid_competence_month(&input.competence_month) =>
        {
            Ok(amount)
        }
        _ => Err(field_error(
            "amount_brl",
            "Selecione contas diferentes, valor em reais válido e datas válidas.",
        )),
    }
}

pub(super) async fn transfer(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let TransferTargets {
        from_account_id,
        to_account_id,
    } = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(id) = target_id(from_account_id.as_ref()) {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    if let Some(id) = target_id(to_account_id.as_ref()) {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    let input: TransferInput = request.validate().await?;
    let amount_cents = check_transfer_input(&input)?;
    let _group_id = finance::transfer(
        firm_id,
        finance::NewTransfer {
            from_account: input.from_account_id,
            to_account: input.to_account_id,
            amount_cents,
            occurred_on: &input.occurred_on,
            competence_month: &input.competence_month,
            description: input.description.trim(),
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}
