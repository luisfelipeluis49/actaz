use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_expenses, finance, finance_books};

const BASE: &str = "/erp/financeiro";

pub fn routes(route: &mut Router) {
    route.get("/erp/financeiro/orcamento", budget_index);
    route.post("/erp/financeiro/orcamento", budget_save);
    route.post("/erp/financeiro/orcamento/copias", budget_copy);
    route.get("/erp/financeiro/livros-e-relatorios", books_index);
    route.get("/erp/financeiro/exportacao", export_index);
    route.get("/erp/financeiro/exportacao/arquivos/{kind}", export_file);
    route.get("/erp/financeiro/retencao", retention_index);
    route.post("/erp/financeiro/retencao", retention_update);
    route.post("/erp/financeiro/retencao/clientes/{id}", client_retention_update);
    route.delete("/erp/financeiro/comprovantes/{id}", delete_receipt);
}

#[laravel::query]
struct BudgetQuery {
    year: Option<i16>,
    id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct BudgetLineInput {
    line_id: Option<i64>,
    category_id: i64,
    month: i16,
    planned_cents: String,
}

#[laravel::input]
#[validate(authenticated)]
struct BudgetInput {
    budget_id: Option<i64>,
    year: i16,
    lines: Vec<BudgetLineInput>,
}

#[laravel::input]
#[validate(authenticated)]
struct BudgetCopyInput {
    from_year: i16,
    to_year: i16,
    adjustment_bps: i32,
}

#[laravel::input]
#[validate(authenticated)]
struct BudgetTargets {
    budget_id: Option<Value>,
    lines: Option<Vec<BudgetLineTargets>>,
}

#[laravel::input]
#[validate(authenticated)]
struct BudgetLineTargets {
    line_id: Option<Value>,
    category_id: Option<Value>,
    month: Option<Value>,
}

#[laravel::query]
struct BooksQuery {
    from: Option<String>,
    until: Option<String>,
}

#[laravel::query]
struct ExportQuery {
    from: Option<String>,
    until: Option<String>,
}

#[laravel::query]
struct ExportTargets {
    kind: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct RetentionInput {
    tax_proceeding_open: bool,
    tax_proceeding_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct ClientRetentionInput {
    contract_mandate_ended_on: Option<String>,
    tax_document: Option<String>,
}

async fn budget_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let query = request.query::<BudgetQuery>().await?;
    let selected_budget_year = if let Some(id) = query.id {
        Some(
            db::query!("SELECT year FROM finance_budgets WHERE firm_id={ctx.firm.id} AND id={id}")
                .scalar::<i16>()
                .await?
                .ok_or_else(|| laravel::abort(404))?,
        )
    } else {
        None
    };
    let year = selected_budget_year.or(query.year).unwrap_or_else(|| {
        laravel::now()
            .in_tz("America/Sao_Paulo")
            .map(|d| d.date().year())
            .unwrap_or(2026)
    });
    let lines = finance_books::budget_lines(ctx.firm.id, year).await?;
    let budgets = finance_books::budgets(ctx.firm.id).await?;
    let categories = finance::categories(ctx.firm.id).await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let fiscal = db::query!("SELECT legal_form,revenue_recognition FROM firms WHERE id={ctx.firm.id}")
        .select_one_as::<(String, String)>()
        .await?
        .unwrap_or_else(|| ("sociedade".to_owned(), "caixa".to_owned()));
    let personal_expenses = finance_books::personal_expenses(ctx.firm.id, year).await?;
    Ok(inertia::render(
        "Erp/Finance/Budget",
        props! { firm => ctx.firm, year, lines, budgets, categories, can_manage,
        legal_form => fiscal.0, recognition => fiscal.1, personal_expenses },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// Checks each submitted line against the line it was loaded from, then parses the planned amounts.
fn resolve_budget_lines(
    lines: &[BudgetLineTargets],
    submitted: Vec<BudgetLineInput>,
) -> laravel::Result<Vec<(i64, i16, i64)>> {
    let mut resolved = Vec::with_capacity(submitted.len());
    for line in submitted {
        if let Some(line_id) = line.line_id {
            let target = lines
                .iter()
                .find(|target| optional_target_id(target.line_id.as_ref()).ok().flatten() == Some(line_id))
                .ok_or_else(|| laravel::abort(404))?;
            if optional_target_id(target.category_id.as_ref())? != Some(line.category_id)
                || optional_target_id(target.month.as_ref())? != Some(i64::from(line.month))
            {
                return Err(laravel::abort(404));
            }
        }
        let cents = line.planned_cents.parse::<i64>().map_err(|_| laravel::abort(422))?;
        if !(1..=12).contains(&line.month) || cents < 0 {
            return Err(laravel::abort(422));
        }
        resolved.push((line.category_id, line.month, cents));
    }
    Ok(resolved)
}

async fn budget_save(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: BudgetTargets = request.parse()?;
    let lines = targets.lines.unwrap_or_default();
    let budget_target = optional_target_id(targets.budget_id.as_ref())?;
    if let Some(id) = budget_target {
        ensure_budget(ctx.firm.id, id).await?;
    }
    for line in &lines {
        if let Some(id) = optional_target_id(line.line_id.as_ref())? {
            let budget_id = budget_target.ok_or_else(|| laravel::abort(422))?;
            ensure_budget_line(ctx.firm.id, budget_id, id).await?;
        }
        if let Some(id) = optional_target_id(line.category_id.as_ref())? {
            ensure_category(ctx.firm.id, id).await?;
        }
    }
    let input: BudgetInput = request.parse()?;
    if !(1900..=2200).contains(&input.year) || input.lines.len() != lines.len() {
        return Err(laravel::abort(422));
    }
    if let Some(id) = input.budget_id {
        let year = ensure_budget(ctx.firm.id, id).await?;
        if year != input.year {
            return Err(laravel::abort(404));
        }
    }
    let resolved = resolve_budget_lines(&lines, input.lines)?;
    finance_books::save_budget(
        ctx.firm.id,
        input.year,
        &resolved,
        member_id(ctx.firm.id, user.id).await?,
        user.id,
    )
    .await?;
    Ok(Redirect::to(format!("{BASE}/orcamento?year={}", input.year)))
}

async fn budget_copy(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: BudgetCopyInput = request.parse()?;
    finance_books::copy_budget(
        ctx.firm.id,
        input.from_year,
        input.to_year,
        input.adjustment_bps,
        member_id(ctx.firm.id, user.id).await?,
        user.id,
    )
    .await?;
    Ok(Redirect::to(format!("{BASE}/orcamento?year={}", input.to_year)))
}

async fn books_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let filters = request.query::<BooksQuery>().await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let default_month = format!("{:04}-{:02}", today.year(), today.month());
    let from = filters.from.unwrap_or_else(|| default_month.clone());
    let until = filters.until.unwrap_or(default_month);
    validate_period(&from, &until)?;
    let report = finance_books::books_report(ctx.firm.id, user.id, &from, &until).await?;
    Ok(inertia::render("Erp/Finance/Books", props! { firm => ctx.firm, from, until, report,
        legal_note => "Sociedades simples não se sujeitam literalmente ao art. 1.179 do Código Civil; a escrituração é necessária na prática tributária." })
        .without_ssr().encrypt_history(true).with_header("cache-control", "private, no-store"))
}

async fn export_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    let filters = request.query::<ExportQuery>().await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let default_month = format!("{:04}-{:02}", today.year(), today.month());
    let from = filters.from.unwrap_or_else(|| default_month.clone());
    let until = filters.until.unwrap_or(default_month);
    validate_period(&from, &until)?;
    let recognition = db::query!("SELECT revenue_recognition FROM firms WHERE id={ctx.firm.id}")
        .scalar::<String>()
        .await?
        .unwrap_or_else(|| "caixa".to_owned());
    Ok(inertia::render("Erp/Finance/Export", props! { firm => ctx.firm, from, until, recognition,
        zip_available => false, formats => ["ledger","accounts","categories","titles","settlements","invoices","withholding","expenses","budget_actual","third_party_subledger","readme"] })
        .without_ssr().encrypt_history(true).with_header("cache-control", "private, no-store"))
}

async fn export_file(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let raw: ExportTargets = request.query().await?;
    if let Some(target) = raw.kind.as_ref() {
        ensure_kind(target, &kind)?;
    }
    let filters = request.query::<ExportQuery>().await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let default_month = format!("{:04}-{:02}", today.year(), today.month());
    let from = filters.from.unwrap_or_else(|| default_month.clone());
    let until = filters.until.unwrap_or(default_month);
    validate_period(&from, &until)?;
    let contents = finance_books::accountant_csv(ctx.firm.id, user.id, &kind, &from, &until).await?;
    finance_books::audit_export(ctx.firm.id, &kind, &from, &until, user.id).await?;
    let row_count = contents.lines().count().saturating_sub(1);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, &format!("finance_book_{kind}"), row_count)
        .await?;
    let extension = if kind == "readme" { "txt" } else { "csv" };
    Ok(Download::new(format!("{kind}.{extension}"), contents.into_bytes())
        .content_type(if extension == "txt" {
            "text/plain; charset=utf-8"
        } else {
            "text/csv; charset=utf-8"
        })
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

async fn retention_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let tax_proceeding = finance_books::tax_proceeding(ctx.firm.id).await?;
    let clients = finance_books::retention_clients(ctx.firm.id).await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Finance/Retention",
        props! { firm => ctx.firm, tax_proceeding, clients, can_manage,
        purge_note => "A eliminação automática ainda não está habilitada (TODO(M7))." },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn retention_update(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: RetentionInput = request.parse()?;
    finance_books::set_tax_proceeding(
        ctx.firm.id,
        input.tax_proceeding_open,
        input.tax_proceeding_note.as_deref(),
        user.id,
    )
    .await?;
    Ok(Redirect::to(format!("{BASE}/retencao")))
}

async fn client_retention_update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: ClientRetentionInput = request.parse()?;
    finance_books::update_client_retention(
        ctx.firm.id,
        id,
        input.contract_mandate_ended_on.as_deref(),
        input.tax_document.as_deref(),
        user.id,
    )
    .await?;
    Ok(Redirect::to(format!("{BASE}/retencao")))
}

async fn delete_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case_id = db::query!(
        "SELECT e.legal_case_id FROM case_expense_receipts r
        JOIN case_expenses e ON e.firm_id=r.firm_id AND e.id=r.expense_id
        WHERE r.firm_id={ctx.firm.id} AND r.id={id}"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, legal_case_id).await?;
    SealedCaseView::record(
        user.id,
        &legal_case,
        crate::models::sealed_case_view::SURFACE_CASE_EXPENSE_RECEIPT,
    )
    .await?;
    case_expenses::delete_receipt(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(format!("{BASE}/despesas")))
}

async fn ensure_category(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn ensure_budget(firm_id: i64, id: i64) -> laravel::Result<i16> {
    db::query!("SELECT year FROM finance_budgets WHERE firm_id={firm_id} AND id={id}")
        .scalar::<i16>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_budget_line(firm_id: i64, budget_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM finance_budget_lines WHERE firm_id={firm_id} AND budget_id={budget_id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    value.and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
}

fn optional_target_id(value: Option<&Value>) -> laravel::Result<Option<i64>> {
    match value {
        Some(value) => target_id(Some(value)).map(Some).ok_or_else(|| laravel::abort(404)),
        None => Ok(None),
    }
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id} AND active")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn validate_period(from: &str, until: &str) -> laravel::Result<()> {
    let valid = |month: &str| {
        let bytes = month.as_bytes();
        bytes.len() == 7
            && bytes[4] == b'-'
            && bytes[..4].iter().all(u8::is_ascii_digit)
            && bytes[5..].iter().all(u8::is_ascii_digit)
            && std::str::from_utf8(&bytes[5..])
                .ok()
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|m| (1..=12).contains(&m))
    };
    if !valid(from) || !valid(until) || from > until {
        return Err(laravel::abort(422));
    }
    Ok(())
}

fn ensure_kind(target: &Value, actual: &str) -> laravel::Result<()> {
    if target.as_str().is_some_and(|kind| kind == actual) {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}
