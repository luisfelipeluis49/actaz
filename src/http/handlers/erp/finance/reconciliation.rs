use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use serde::Serialize;
use serde_json::{Value, json};

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::bank_reconciliation::StatementError;
use crate::services::sod::{self, SodRule};
use crate::services::{bank_reconciliation, crm_funnel::field_error, finance};

#[derive(Serialize, laravel::db::FromRow)]
struct ImportDetails {
    id: i64,
    account_id: i64,
    period_from: String,
    period_to: String,
    file_kind: String,
    line_count: i32,
    closing_balance_cents: Option<String>,
}

pub(super) async fn reconciliation_import(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_imports", id).await?;
    let details = db::query!(
        "SELECT id, account_id, period_from::text AS period_from, period_to::text AS period_to,
        file_kind, line_count, closing_balance_cents::text AS closing_balance_cents
        FROM bank_statement_imports WHERE firm_id = {ctx.firm.id} AND id = {id}"
    )
    .select_one_as::<ImportDetails>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    Ok(Json(details)
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

#[laravel::query]
struct ReconciliationFilters {
    account_id: Option<i64>,
    from: Option<String>,
    until: Option<String>,
    pending_page: Option<i64>,
    reconciled_page: Option<i64>,
    ignored_page: Option<i64>,
}

pub(super) async fn visible_case_reference(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<Option<String>> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok(None);
    }
    let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    if LegalCasePolicy::view(user, &legal_case).await {
        SealedCaseView::record(user.id, &legal_case, "finance_entry").await?;
        let text = legal_case.text();
        Ok(Some(text.case_number.unwrap_or(text.title)))
    } else {
        Ok(None)
    }
}

async fn redact_reconciliation_lines(
    user: &User,
    firm_id: i64,
    lines: &mut [bank_reconciliation::StatementLineView],
) -> laravel::Result<()> {
    for line in lines {
        for suggestion in &mut line.suggestions {
            let Some(case_id) = suggestion.legal_case_id else {
                continue;
            };
            if let Some(reference) = visible_case_reference(user, firm_id, case_id).await? {
                suggestion.case_reference = Some(reference);
            } else {
                suggestion.description = "Processo restrito".to_owned();
                suggestion.case_reference = Some("Processo restrito".to_owned());
            }
        }
        if let Some(case_id) = line.matched_entry_legal_case_id {
            if let Some(reference) = visible_case_reference(user, firm_id, case_id).await? {
                line.matched_entry_case_reference = Some(reference);
            } else {
                line.matched_entry_description = Some("Processo restrito".to_owned());
                line.matched_entry_case_reference = Some("Processo restrito".to_owned());
            }
        }
    }
    Ok(())
}

/// Month range of the statement lines (defaults to the current month); the selected account must exist.
async fn reconciliation_range(
    firm_id: i64,
    selected_account_id: Option<i64>,
    filters: &ReconciliationFilters,
) -> laravel::Result<(String, String)> {
    let month = db::query!("SELECT to_char(CURRENT_DATE, 'YYYY-MM')")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    if let Some(account_id) = selected_account_id {
        ensure_exists(firm_id, "finance_accounts", account_id).await?;
    }
    let from = filters.from.as_deref().unwrap_or(&month);
    let until = filters.until.as_deref().unwrap_or(&month);
    if !valid_month(from) || !valid_month(until) || from > until {
        return Err(field_error("from", "Informe um intervalo mensal válido."));
    }
    Ok((from.to_owned(), until.to_owned()))
}

type AccountPages = (
    bank_reconciliation::StatementLinePage,
    bank_reconciliation::StatementLinePage,
    bank_reconciliation::StatementLinePage,
    Option<bank_reconciliation::Summary>,
);

/// Pending, reconciled and ignored line pages (redacted) plus the summary; empty when no account is selected.
async fn account_pages(
    user: &User,
    firm_id: i64,
    selected_account_id: Option<i64>,
    from: &str,
    until: &str,
    filters: &ReconciliationFilters,
) -> laravel::Result<AccountPages> {
    let Some(account_id) = selected_account_id else {
        let empty = || bank_reconciliation::StatementLinePage {
            lines: Vec::new(),
            page: 1,
            last_page: 1,
        };
        return Ok((empty(), empty(), empty(), None));
    };
    let mut pending = statement_page(firm_id, account_id, "pendente", from, until, filters.pending_page).await?;
    let mut reconciled =
        statement_page(firm_id, account_id, "conciliado", from, until, filters.reconciled_page).await?;
    let mut ignored = statement_page(firm_id, account_id, "ignorado", from, until, filters.ignored_page).await?;
    let summary = bank_reconciliation::summary(firm_id, account_id, from, until).await?;
    redact_reconciliation_lines(user, firm_id, &mut pending.lines).await?;
    redact_reconciliation_lines(user, firm_id, &mut reconciled.lines).await?;
    redact_reconciliation_lines(user, firm_id, &mut ignored.lines).await?;
    Ok((pending, reconciled, ignored, Some(summary)))
}

async fn statement_page(
    firm_id: i64,
    account_id: i64,
    status: &str,
    from: &str,
    until: &str,
    page: Option<i64>,
) -> laravel::Result<bank_reconciliation::StatementLinePage> {
    bank_reconciliation::statement_lines_page(firm_id, account_id, status, from, until, page.unwrap_or(1)).await
}

pub(super) async fn reconciliation_index(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let filters = request.query::<ReconciliationFilters>().await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let selected_account_id = filters
        .account_id
        .or_else(|| accounts.iter().find(|account| account.active).map(|account| account.id));
    let (from, until) = reconciliation_range(ctx.firm.id, selected_account_id, &filters).await?;
    let categories = finance::categories(ctx.firm.id).await?;
    let (pending, reconciled, ignored, summary) =
        account_pages(&user, ctx.firm.id, selected_account_id, &from, &until, &filters).await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Finance/Reconciliation",
        props! {
            firm => ctx.firm,
            accounts => accounts,
            categories => categories,
            selected_account_id => selected_account_id,
            filters => json!({"from": from, "until": until}),
            pending_lines => pending.lines,
            reconciled_lines => reconciled.lines,
            ignored_lines => ignored.lines,
            pending_pagination => json!({"page": pending.page, "last_page": pending.last_page}),
            reconciled_pagination => json!({"page": reconciled.page, "last_page": reconciled.last_page}),
            ignored_pagination => json!({"page": ignored.page, "last_page": ignored.last_page}),
            summary => summary,
            can_manage => can_manage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct ImportStatementInput {
    account_id: i64,
    #[validate(
        required.message("Selecione um arquivo OFX ou CSV."),
        extensions("csv", "ofx", "xml").message("Envie um arquivo OFX ou CSV."),
        max_kilobytes(2048).message("O arquivo deve ter no máximo 2 MB.")
    )]
    statement: UploadedFile,
}

#[laravel::input]
#[validate(authenticated)]
struct ImportTargets {
    account_id: Option<Value>,
}

pub(super) async fn import_statement(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let ImportTargets { account_id } = request.parse()?;
    if let Some(id) = target_id(account_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let input: ImportStatementInput = request.validate().await?;
    if input.statement.size() as usize > bank_reconciliation::MAX_FILE_BYTES {
        return Err(field_error("statement", "O arquivo deve ter no máximo 2 MB."));
    }
    let bytes = input.statement.bytes().await?;
    if bank_reconciliation::has_multiple_statement_accounts(&bytes) {
        return Err(field_error("statement", "O arquivo contém mais de uma conta."));
    }
    let parsed = bank_reconciliation::parse_statement(&bytes).map_err(refused_statement)?;
    let from = parsed.period_from[..7].to_owned();
    let until = parsed.period_to[..7].to_owned();
    let result =
        bank_reconciliation::import_statement(ctx.firm.id, input.account_id, parsed, ctx.membership.id, user.id)
            .await?;
    Ok(Redirect::to(format!(
        "{PATH}/conciliacao?account_id={}&from={from}&until={until}",
        input.account_id
    ))
    .with(
        "status",
        format!(
            "{} linhas importadas; {} duplicadas ignoradas.",
            result.imported, result.skipped
        ),
    ))
}

#[laravel::input]
#[validate(authenticated)]
struct EntryTarget {
    entry_id: Option<Value>,
}

pub(super) async fn confirm_reconciliation(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_lines", id).await?;
    let target: EntryTarget = request.parse()?;
    if let Some(entry_id) = target_id(target.entry_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_entries", entry_id).await?;
    }
    let input: EntryTargetInput = request.validate().await?;
    let creator_user_id = db::query!(
        "SELECT fu.user_id FROM finance_entries e
         JOIN firm_user fu ON fu.firm_id = e.firm_id AND fu.id = e.created_by
         WHERE e.firm_id = {ctx.firm.id} AND e.id = {input.entry_id}"
    )
    .scalar::<i64>()
    .await?;
    sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id,
        SodRule::BankReconciliationMatch,
        "FinanceEntry",
        input.entry_id,
    )
    .await?;
    let account_id = statement_line_account(ctx.firm.id, id).await?;
    bank_reconciliation::confirm_match(ctx.firm.id, id, input.entry_id, ctx.membership.id, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

#[laravel::input]
#[validate(authenticated)]
struct EntryTargetInput {
    entry_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
struct CategoryTarget {
    category_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct CategoryTargetInput {
    category_id: i64,
    /// Money out on an income category: the person confirms that it gives income back.
    #[serde(default)]
    income_refund: bool,
}

pub(super) async fn create_reconciliation_entry(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_lines", id).await?;
    let target: CategoryTarget = request.parse()?;
    if let Some(category_id) = target_id(target.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", category_id).await?;
    }
    let input: CategoryTargetInput = request.validate().await?;
    let account_id = statement_line_account(ctx.firm.id, id).await?;
    let category = bank_reconciliation::LineCategory {
        id: input.category_id,
        income_refund: input.income_refund,
    };
    bank_reconciliation::create_from_line(ctx.firm.id, id, category, ctx.membership.id, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

#[laravel::input]
#[validate(authenticated)]
struct IgnoreLineInput {
    #[validate(required.message("Informe o motivo."), max_length(160).message("Use até 160 caracteres."))]
    reason: String,
}

pub(super) async fn ignore_reconciliation_line(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_lines", id).await?;
    let input: IgnoreLineInput = request.validate().await?;
    let account_id = statement_line_account(ctx.firm.id, id).await?;
    bank_reconciliation::ignore_line(ctx.firm.id, id, input.reason.trim(), true, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

pub(super) async fn unignore_reconciliation_line(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_lines", id).await?;
    let account_id = statement_line_account(ctx.firm.id, id).await?;
    bank_reconciliation::ignore_line(ctx.firm.id, id, "", false, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

pub(super) async fn unmatch_reconciliation_line(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "bank_statement_lines", id).await?;
    let account_id = statement_line_account(ctx.firm.id, id).await?;
    bank_reconciliation::unmatch(ctx.firm.id, id, ctx.membership.id, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

async fn statement_line_account(firm_id: i64, line_id: i64) -> laravel::Result<i64> {
    db::query!("SELECT account_id FROM bank_statement_lines WHERE firm_id = {firm_id} AND id = {line_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The answer to a file that was not read. It names lines and reasons, never what the lines hold.
fn refused_statement(error: StatementError) -> laravel::Error {
    match error {
        StatementError::Ofx => field_error(
            "statement",
            "Nada foi importado: o arquivo não segue o layout OFX esperado.",
        ),
        StatementError::Csv(faults) => field_error("statement", &faults.message()),
    }
}
