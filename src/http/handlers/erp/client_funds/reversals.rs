use super::*;

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ReversalInput {
    pub(super) reversed_on: String,
    pub(super) reason: String,
}

pub(super) async fn reverse_statement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_statements", id).await?;
    for item in client_funds::statement_items(ctx.firm.id, id).await? {
        if let Some(case_id) = item.legal_case_id {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement_reversal").await?;
            }
        }
    }
    for expense in client_funds::statement_expenses(ctx.firm.id, id).await? {
        let case = LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_statement_reversal").await?;
        }
    }
    let input: ReversalInput = request.validate().await?;
    client_funds::reverse_statement(
        ctx.firm.id,
        id,
        client_funds::NewReversal {
            reversed_on: &input.reversed_on,
            reason: &input.reason,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("{PATH}/prestacoes/{id}")))
}

pub(super) async fn reverse_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_receipts", id).await?;
    let firm_id = ctx.firm.id;
    let case_id = db::query!("SELECT legal_case_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_receipt_reversal").await?;
        }
    }
    let input: ReversalInput = request.validate().await?;
    client_funds::reverse_receipt(
        ctx.firm.id,
        id,
        client_funds::NewReversal {
            reversed_on: &input.reversed_on,
            reason: &input.reason,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct BankDetailsInput {
    pub(super) details: String,
}

pub(super) async fn save_bank_details(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", id).await?;
    let input: BankDetailsInput = request.validate().await?;
    client_funds::set_bank_details(ctx.firm.id, id, &input.details, user.id).await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn delete_bank_details(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", id).await?;
    client_funds::delete_bank_details(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}
