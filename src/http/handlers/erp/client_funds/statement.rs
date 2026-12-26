use super::*;
use crate::support::lenient_encrypted::{UNAVAILABLE_TO_CLIENT, outside};

const PRINT: &str = "Erp/Finance/ClientFundPrint";

#[laravel::input]
#[validate(authenticated)]
pub(super) struct StatementTargets {
    pub(super) receipt_ids: Vec<Value>,
    pub(super) authorization_id: Option<Value>,
    pub(super) case_fee_agreement_id: Option<Value>,
    pub(super) expense_ids: Vec<Value>,
    pub(super) fee_title_ids: Option<Vec<Value>>,
    pub(super) holding_account_id: Option<Value>,
    pub(super) firm_account_id: Option<Value>,
    pub(super) destination_account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct StatementInput {
    pub(super) receipt_ids: Vec<i64>,
    pub(super) authorization_id: Option<i64>,
    pub(super) case_fee_agreement_id: Option<i64>,
    pub(super) fee_cents: String,
    /// What a fee kept without a title stands for: the case and `mes:<yyyy-mm>`, `parcela:<id>` or `nenhum`.
    pub(super) fee_case_id: Option<i64>,
    pub(super) fee_target: Option<String>,
    pub(super) expense_ids: Vec<i64>,
    pub(super) fee_title_ids: Option<Vec<i64>>,
    pub(super) confirm_free_standing_fee_retention: Option<bool>,
    pub(super) tax_cents: String,
    pub(super) tax_description: Option<String>,
    pub(super) holding_account_id: i64,
    pub(super) firm_account_id: i64,
    pub(super) destination_account_id: i64,
    pub(super) transferred_on: String,
    pub(super) proof_reference: String,
}

/// Targets resolved and existence-checked from the request, before the body is validated.
struct StatementRefs {
    receipt_ids: Vec<i64>,
    authorization_id: Option<i64>,
    case_fee_agreement_id: Option<i64>,
    expense_ids: Vec<i64>,
    fee_title_ids: Vec<i64>,
    holding: i64,
    firm_account: i64,
    destination: i64,
}

pub(super) async fn store_statement(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: StatementTargets = request.parse()?;
    let refs = resolve_statement_targets(&user, &ctx, &targets).await?;
    let input: StatementInput = request.validate().await?;
    let (fee, tax) = check_statement_body(&input, &refs)?;
    if let Some(case_id) = input.fee_case_id {
        record_case_view(&user, &ctx, case_id, "client_fund_statement").await?;
    }
    enforce_release_sod(&user, &ctx, &refs).await?;
    let id = persist_statement(&ctx, &user, &input, &refs, fee, tax).await?;
    Ok(Redirect::to(format!("{PATH}/prestacoes/{id}")))
}

async fn resolve_statement_targets(
    user: &User,
    ctx: &FirmContext,
    targets: &StatementTargets,
) -> laravel::Result<StatementRefs> {
    let receipt_ids = target_ids(&targets.receipt_ids)?;
    if receipt_ids.is_empty() {
        return Err(field_error("receipt_ids", "Selecione recibos."));
    }
    for id in &receipt_ids {
        ensure_exists(ctx.firm.id, "client_fund_receipts", *id).await?;
    }
    let authorization_id = target_id(targets.authorization_id.as_ref());
    check_authorization_target(user, ctx, authorization_id).await?;
    let case_fee_agreement_id = target_id(targets.case_fee_agreement_id.as_ref());
    if let Some(id) = case_fee_agreement_id {
        check_case_fee_agreement_target(user, ctx, id).await?;
    }
    let expense_ids = target_ids(&targets.expense_ids)?;
    check_expense_targets(user, ctx, &expense_ids).await?;
    let fee_title_ids = target_ids(targets.fee_title_ids.as_deref().unwrap_or_default())?;
    check_fee_title_targets(user, ctx, &fee_title_ids).await?;
    let (holding, firm_account, destination) = check_account_targets(ctx, targets).await?;
    check_receipt_sealed_cases(user, ctx, &receipt_ids).await?;
    Ok(StatementRefs {
        receipt_ids,
        authorization_id,
        case_fee_agreement_id,
        expense_ids,
        fee_title_ids,
        holding,
        firm_account,
        destination,
    })
}

async fn check_authorization_target(
    user: &User,
    ctx: &FirmContext,
    authorization_id: Option<i64>,
) -> laravel::Result<()> {
    let Some(id) = authorization_id else {
        return Ok(());
    };
    ensure_exists(ctx.firm.id, "fee_retention_authorizations", id).await?;
    let firm_id = ctx.firm.id;
    let legal_case_id =
        db::query!("SELECT legal_case_id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = legal_case_id {
        record_case_view(user, ctx, case_id, "client_fund_statement").await?;
    }
    Ok(())
}

async fn check_case_fee_agreement_target(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<()> {
    ensure_exists(ctx.firm.id, "case_fee_agreements", id).await?;
    let firm_id = ctx.firm.id;
    let case_id = db::query!("SELECT legal_case_id FROM case_fee_agreements WHERE firm_id={firm_id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    record_case_view(user, ctx, case_id, "client_fund_statement").await
}

async fn check_expense_targets(user: &User, ctx: &FirmContext, expense_ids: &[i64]) -> laravel::Result<()> {
    let firm_id = ctx.firm.id;
    for &expense_id in expense_ids {
        ensure_exists(firm_id, "case_expenses", expense_id).await?;
        let case_id = db::query!("SELECT legal_case_id FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        record_case_view(user, ctx, case_id, "client_fund_statement").await?;
    }
    Ok(())
}

async fn check_fee_title_targets(user: &User, ctx: &FirmContext, fee_title_ids: &[i64]) -> laravel::Result<()> {
    let firm_id = ctx.firm.id;
    for &title_id in fee_title_ids {
        ensure_exists(firm_id, "finance_titles", title_id).await?;
        let case_id =
            db::query!("SELECT legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}")
                .scalar::<Option<i64>>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
        if let Some(case_id) = case_id {
            record_case_view(user, ctx, case_id, "client_fund_fee_title").await?;
        }
    }
    Ok(())
}

async fn check_account_targets(ctx: &FirmContext, targets: &StatementTargets) -> laravel::Result<(i64, i64, i64)> {
    let holding = target_id(targets.holding_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", holding).await?;
    let firm_account = target_id(targets.firm_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", firm_account).await?;
    let destination = target_id(targets.destination_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", destination).await?;
    Ok((holding, firm_account, destination))
}

async fn check_receipt_sealed_cases(user: &User, ctx: &FirmContext, receipt_ids: &[i64]) -> laravel::Result<()> {
    let firm_id = ctx.firm.id;
    for &receipt_id in receipt_ids {
        let case_id =
            db::query!("SELECT legal_case_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten();
        if let Some(case_id) = case_id {
            record_case_view(user, ctx, case_id, "client_fund_statement").await?;
        }
    }
    Ok(())
}

/// Re-checks the validated body against the resolved targets, then parses the cent amounts.
fn check_statement_body(input: &StatementInput, refs: &StatementRefs) -> laravel::Result<(i64, i64)> {
    if input.receipt_ids != refs.receipt_ids
        || input.authorization_id != refs.authorization_id
        || input.case_fee_agreement_id != refs.case_fee_agreement_id
        || input.expense_ids != refs.expense_ids
        || input.fee_title_ids.as_deref().unwrap_or_default() != refs.fee_title_ids
        || input.holding_account_id != refs.holding
        || input.firm_account_id != refs.firm_account
        || input.destination_account_id != refs.destination
    {
        return Err(laravel::abort(404));
    }
    let fee = parse_cents(&input.fee_cents, "fee_cents")?;
    let tax = parse_cents(&input.tax_cents, "tax_cents")?;
    if input.authorization_id.is_some() && refs.case_fee_agreement_id.is_some() {
        return Err(field_error(
            "authorization_id",
            "Escolha uma única base para a retenção de honorários.",
        ));
    }
    Ok((fee, tax))
}

fn parse_cents(value: &str, field: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| field_error(field, "Informe um valor válido."))
}

/// Separation of duties: the person releasing the money must differ from the one who created the basis.
async fn enforce_release_sod(user: &User, ctx: &FirmContext, refs: &StatementRefs) -> laravel::Result<()> {
    if let Some(auth_id) = refs.authorization_id {
        enforce_authorization_sod(user, ctx, auth_id).await
    } else if let Some(agreement_id) = refs.case_fee_agreement_id {
        enforce_agreement_sod(user, ctx, agreement_id).await
    } else if let Some(&first_receipt_id) = refs.receipt_ids.first() {
        enforce_receipt_sod(user, ctx, &refs.receipt_ids, first_receipt_id).await
    } else {
        Ok(())
    }
}

async fn enforce_authorization_sod(user: &User, ctx: &FirmContext, auth_id: i64) -> laravel::Result<()> {
    let requester_user_id = db::query!(
        "SELECT fu.user_id FROM fee_retention_authorizations a
         JOIN firm_user fu ON fu.firm_id = a.firm_id AND fu.id = a.created_by
         WHERE a.firm_id = {ctx.firm.id} AND a.id = {auth_id}"
    )
    .scalar::<i64>()
    .await?;
    crate::services::sod::enforce(
        ctx.firm.id,
        user.id,
        requester_user_id.or(Some(user.id)),
        crate::services::sod::SodRule::ClientFundsRelease,
        "FeeRetentionAuthorization",
        auth_id,
    )
    .await
}

async fn enforce_agreement_sod(user: &User, ctx: &FirmContext, agreement_id: i64) -> laravel::Result<()> {
    let creator_user_id = db::query!(
        "SELECT fu.user_id FROM case_fee_agreements a
         JOIN firm_user fu ON fu.firm_id = a.firm_id AND fu.id = a.created_by
         WHERE a.firm_id = {ctx.firm.id} AND a.id = {agreement_id}"
    )
    .scalar::<i64>()
    .await?;
    crate::services::sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id.or(Some(user.id)),
        crate::services::sod::SodRule::ClientFundsRelease,
        "CaseFeeAgreement",
        agreement_id,
    )
    .await
}

async fn enforce_receipt_sod(
    user: &User,
    ctx: &FirmContext,
    receipt_ids: &[i64],
    first_receipt_id: i64,
) -> laravel::Result<()> {
    let creators = receipt_creators(ctx, receipt_ids).await?;
    let creator_user_id = if creators.is_empty() || creators.contains(&user.id) {
        Some(user.id)
    } else {
        creators.first().copied()
    };
    crate::services::sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id,
        crate::services::sod::SodRule::ClientFundsRelease,
        "ClientFundReceipt",
        first_receipt_id,
    )
    .await
}

async fn receipt_creators(ctx: &FirmContext, receipt_ids: &[i64]) -> laravel::Result<Vec<i64>> {
    let mut creators = Vec::with_capacity(receipt_ids.len());
    for &rid in receipt_ids {
        if let Some(uid) = db::query!(
            "SELECT fu.user_id FROM client_fund_receipts r
             JOIN firm_user fu ON fu.firm_id = r.firm_id AND fu.id = r.created_by
             WHERE r.firm_id = {ctx.firm.id} AND r.id = {rid}"
        )
        .scalar::<i64>()
        .await?
        {
            creators.push(uid);
        }
    }
    Ok(creators)
}

async fn persist_statement(
    ctx: &FirmContext,
    user: &User,
    input: &StatementInput,
    refs: &StatementRefs,
    fee: i64,
    tax: i64,
) -> laravel::Result<i64> {
    let statement = client_funds::NewStatement {
        receipt_ids: &refs.receipt_ids,
        fee_cents: fee,
        fee_for: fee_for(input.fee_case_id, input.fee_target.as_deref()),
        authorization_id: input.authorization_id,
        expense_ids: &refs.expense_ids,
        tax_cents: tax,
        tax_description: input.tax_description.as_deref(),
        holding_account_id: refs.holding,
        firm_account_id: refs.firm_account,
        destination_account_id: refs.destination,
        transferred_on: &input.transferred_on,
        proof_reference: &input.proof_reference,
        created_by: ctx.membership.id,
        audit_user_id: user.id,
    };
    let confirmed = input.confirm_free_standing_fee_retention.unwrap_or(false);
    if let Some(agreement_id) = refs.case_fee_agreement_id {
        client_funds::create_statement_with_case_fee_agreement_and_titles(
            ctx.firm.id,
            agreement_id,
            statement,
            &refs.fee_title_ids,
            confirmed,
        )
        .await
    } else if refs.fee_title_ids.is_empty() {
        client_funds::create_statement_confirmed_free_standing(ctx.firm.id, statement, confirmed).await
    } else {
        client_funds::create_statement_with_fee_titles(ctx.firm.id, statement, &refs.fee_title_ids).await
    }
}

/// An empty answer is none.
pub(super) fn fee_for(case_id: Option<i64>, target: Option<&str>) -> Option<client_funds::FeeFor<'_>> {
    let target = target.map(str::trim).filter(|target| !target.is_empty())?;
    Some(client_funds::FeeFor { case_id, target })
}

/// Loads the case behind a client fund item and records a view if it is sealed.
pub(super) async fn record_case_view(
    user: &User,
    ctx: &FirmContext,
    case_id: i64,
    reason: &'static str,
) -> laravel::Result<()> {
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, reason).await?;
    }
    Ok(())
}

pub(super) async fn show_statement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Page> {
    render_statement(user, id, "Erp/Finance/ClientFundStatement").await
}

pub(super) async fn print_statement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Page> {
    render_statement(user, id, PRINT).await
}

pub(super) async fn render_statement(user: User, id: i64, component: &str) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_statements", id).await?;
    let mut statement = client_funds::statement(ctx.firm.id, id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut items = client_funds::statement_items(ctx.firm.id, id).await?;
    let mut expenses = client_funds::statement_expenses(ctx.firm.id, id).await?;
    name_visible_cases(&user, &ctx, (&mut items, &mut expenses), component == PRINT).await?;
    if component == PRINT {
        write_for_client(&mut statement, &mut items, &mut expenses);
    }
    let can_manage = user.authorize(FinancePolicy::manage, ctx.firm.id).await.is_ok();
    let fee_question = statement_question(&user, &ctx, id).await?;
    Ok(inertia::render(
        component,
        props! {firm=>ctx.firm,statement=>statement,items=>items,expenses=>expenses,fee_question=>fee_question,can_manage=>can_manage},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// The printed statement goes to the client, who reads whom to ask in the place of a text that no key opens (#519).
fn write_for_client(
    statement: &mut client_funds::ClientFundStatementRow,
    items: &mut [client_funds::StatementItemRow],
    expenses: &mut [client_funds::StatementExpenseRow],
) {
    let neutral = |text: &mut String| *text = outside(std::mem::take(text), UNAVAILABLE_TO_CLIENT);
    neutral(&mut statement.proof_reference);
    statement.tax_description.iter_mut().for_each(neutral);
    for item in items {
        item.authorization_reference.iter_mut().for_each(neutral);
        item.authorization_clause.iter_mut().for_each(neutral);
    }
    for expense in expenses {
        neutral(&mut expense.description);
        expense.proof_reference.iter_mut().for_each(neutral);
    }
}

/// Puts the name of each case on its lines. One case that the person may not see hides the whole statement. The client
/// reads a number and never the firm's own title of the case, and neither of them once the case is sealed.
async fn name_visible_cases(
    user: &User,
    ctx: &FirmContext,
    (items, expenses): (
        &mut [client_funds::StatementItemRow],
        &mut [client_funds::StatementExpenseRow],
    ),
    for_client: bool,
) -> laravel::Result<()> {
    let receipts = items
        .iter_mut()
        .map(|item| (item.legal_case_id, &mut item.case_reference));
    let costs = expenses
        .iter_mut()
        .map(|expense| (Some(expense.legal_case_id), &mut expense.case_reference));
    for (case_id, reference) in receipts.chain(costs) {
        let Some(case_id) = case_id else { continue };
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            return Err(laravel::abort(404));
        }
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
        }
        *reference = if for_client {
            case.case_number
        } else {
            Some(case_name(&case))
        };
    }
    Ok(())
}
