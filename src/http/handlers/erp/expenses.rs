use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Download, Request, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, FinancePolicy, FirmUser, LegalCase, LegalCasePolicy, SealedCaseView, User};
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
struct ExpenseFilterTargets {
    case_id: Option<Value>,
    contact_id: Option<Value>,
    status: Option<Value>,
    funding_state: Option<Value>,
    page: Option<Value>,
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

async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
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

async fn case_index(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let legal_case = visible_case(&user, ctx.firm.id, id).await?;
    render(&user, &ctx, Some(legal_case.id), None, None, None, 1).await
}

async fn render(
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
struct CancelExpense {
    reason: String,
}

async fn upload_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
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
    let input: ReceiptInput = request.validate().await?;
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
    let legal_case = visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    SealedCaseView::record(
        user.id,
        &legal_case,
        crate::models::sealed_case_view::SURFACE_CASE_EXPENSE_RECEIPT,
    )
    .await?;
    let (bytes, mime, name) = case_expenses::download_receipt(ctx.firm.id, id).await?;
    let disposition = case_expenses::receipt_content_disposition(&name, &mime);
    Ok(Download::new("comprovante", bytes)
        .content_type(&mime)
        .with_headers([
            ("content-disposition", disposition),
            ("x-content-type-options", "nosniff".to_owned()),
            ("cache-control", "private, no-store".to_owned()),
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

async fn resolve_contact_filter(raw: &ExpenseFilterTargets, firm_id: i64) -> laravel::Result<Option<i64>> {
    let contact_id = target_id(raw.contact_id.as_ref());
    if raw_target_is_present(raw.contact_id.as_ref()) && contact_id.is_none() {
        return Err(field_error("contact_id", "Informe um cliente válido."));
    }
    if let Some(contact_id) = contact_id {
        ensure_exists(firm_id, "contacts", contact_id).await?;
    }
    Ok(contact_id)
}

fn validate_filters(raw: &ExpenseFilterTargets) -> laravel::Result<(Option<String>, Option<String>)> {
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

fn filter_text(value: Option<&Value>, field: &str) -> laravel::Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(field_error(field, "Informe um filtro válido.")),
    }
}

fn raw_target_is_present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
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
