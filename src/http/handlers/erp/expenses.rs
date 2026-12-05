use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Download, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, FinancePolicy, FirmUser, LegalCase, LegalCasePolicy, User};
use crate::services::{case_expenses, finance};

const PATH: &str = "/erp/financeiro/despesas";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/juridico/cases/{id}/despesas", case_index);
    route.post(PATH, store);
    route.put("/erp/financeiro/despesas/{id}", update);
    route.post("/erp/financeiro/despesas/{id}/cancelamentos", cancel);
    route.post("/erp/financeiro/despesas/{id}/comprovantes", upload_receipt);
    route.get("/erp/financeiro/comprovantes/{id}", download_receipt);
    route.post("/erp/financeiro/despesas/reembolsos", reimbursement);
    route.post(
        "/erp/financeiro/despesas/{id}/reembolso-parte-contraria",
        opponent_reimbursement,
    );
}

#[laravel::query]
struct ExpenseFilters {
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<String>,
    funding_state: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct ExpenseTargets {
    legal_case_id: Option<Value>,
    category_id: Option<Value>,
    payment_account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ExpenseInput {
    legal_case_id: i64,
    incurred_on: String,
    amount_brl: String,
    category_id: i64,
    description: String,
    supplier: Option<String>,
    reimbursable: bool,
    funding_state: String,
    paid_on: Option<String>,
    payment_account_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReceiptInput {
    #[validate(required, max_kilobytes(10240))]
    receipt: UploadedFile,
}

#[laravel::input]
#[validate(authenticated)]
struct ReimbursementTargets {
    expense_ids: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReimbursementInput {
    expense_ids: Vec<i64>,
    due_on: String,
}

#[laravel::input]
#[validate(authenticated)]
struct OpponentTargets {
    account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct OpponentInput {
    account_id: i64,
    amount_brl: String,
    received_on: String,
}

async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ExpenseFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    if let Some(case_id) = filters.case_id {
        user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
        let legal_case = visible_case(&user, ctx.firm.id, case_id).await?;
        return render(
            &user,
            &ctx,
            Some(legal_case.id),
            filters.contact_id,
            filters.status.as_deref(),
            filters.funding_state.as_deref(),
        )
        .await;
    }
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    if let Some(contact_id) = filters.contact_id {
        ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    }
    render(
        &user,
        &ctx,
        None,
        filters.contact_id,
        filters.status.as_deref(),
        filters.funding_state.as_deref(),
    )
    .await
}

async fn case_index(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let legal_case = visible_case(&user, ctx.firm.id, id).await?;
    render(&user, &ctx, Some(legal_case.id), None, None, None).await
}

async fn render(
    user: &User,
    ctx: &FirmContext,
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<&str>,
    funding_state: Option<&str>,
) -> laravel::Result<Page> {
    let mut expenses = case_expenses::list(ctx.firm.id, case_id, contact_id, status, funding_state).await?;
    for expense in &mut expenses {
        let visible =
            match LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id.unwrap_or_default()).await {
                Ok(legal_case) if LegalCasePolicy::view(user, &legal_case).await => {
                    let text = legal_case.text();
                    expense.case_reference = text.case_number.unwrap_or(text.title);
                    true
                }
                _ => false,
            };
        if !visible {
            expense.legal_case_id = None;
            expense.case_reference = "Processo restrito".to_owned();
            expense.description = "Processo restrito".to_owned();
            expense.supplier = None;
        } else {
            expense.receipts = case_expenses::receipts(ctx.firm.id, expense.id).await?;
        }
    }
    let can_manage = FinancePolicy::manage(user, ctx.firm.id).await;
    let accounts = if can_manage {
        finance::accounts(ctx.firm.id).await?
    } else {
        Vec::new()
    };
    let categories = finance::categories(ctx.firm.id)
        .await?
        .into_iter()
        .filter(|category| category.nature == "despesa")
        .collect::<Vec<_>>();
    Ok(inertia::render(
        "Erp/Finance/Expenses",
        props! {
            firm => ctx.firm.clone(),
            expenses => expenses,
            accounts => accounts,
            categories => categories,
            case_id => case_id,
            contact_id => contact_id,
            can_manage => can_manage,
            is_case_context => case_id.is_some(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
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

async fn update(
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
    let targets: ExpenseTargets = request.parse()?;
    let case_id = target_id(targets.legal_case_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    visible_case(&user, ctx.firm.id, case_id).await?;
    if let Some(id) = target_id(targets.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(targets.payment_account_id.as_ref()) {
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
            payment_account_id: None,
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

async fn cancel(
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
    let input: CancelExpense = request.parse()?;
    case_expenses::cancel(ctx.firm.id, id, &input.reason, user.id).await?;
    Ok(Redirect::to(format!(
        "/erp/juridico/cases/{}/despesas",
        existing.legal_case_id.ok_or_else(|| laravel::abort(404))?
    ))
    .with("status", "Despesa cancelada."))
}

#[laravel::input]
#[validate(authenticated)]
struct CancelExpense {
    reason: String,
}

async fn upload_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ReceiptInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let expense = case_expenses::one(ctx.firm.id, id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    case_expenses::store_receipt(ctx.firm.id, id, &input.receipt, user.id).await?;
    Ok(Redirect::to(format!(
        "/erp/juridico/cases/{}/despesas",
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?
    ))
    .with("status", "Comprovante anexado."))
}

async fn download_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let expense_id = db::query!("SELECT expense_id FROM case_expense_receipts WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    let (bytes, mime, _name) = case_expenses::download_receipt(ctx.firm.id, id).await?;
    Ok(Download::new("comprovante", bytes)
        .content_type(&mime)
        .with_headers([
            ("content-disposition", "attachment; filename=\"comprovante\""),
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

async fn reimbursement(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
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

async fn opponent_reimbursement(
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

async fn visible_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    Ok(legal_case)
}

async fn ensure_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<()> {
    let exists = match table {
        "contacts" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM contacts WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "legal_cases" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM legal_cases WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "finance_categories" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM finance_categories WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "finance_accounts" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        _ => Some(false),
    }
    .unwrap_or(false);
    if exists { Ok(()) } else { Err(laravel::abort(404)) }
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    value?.as_i64().or_else(|| value?.as_str()?.parse().ok())
}

fn target_ids(value: Option<&Value>) -> Vec<i64> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
        .collect()
}

fn valid_date(value: &str) -> bool {
    value.parse::<laravel::time::civil::Date>().is_ok()
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
