//! Finance routes for rule 8, rule 20's minimum Livro-Caixa export, rules 21 and 22.
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User, record_activity};
use crate::services::{crm_funnel::field_error, finance};

const PATH: &str = "/erp/financeiro";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/contas", create_account);
    route.patch("/erp/financeiro/contas/{id}", deactivate_account);
    route.post("/erp/financeiro/categorias", create_category);
    route.patch("/erp/financeiro/categorias/{id}", update_category);
    route.post("/erp/financeiro/lancamentos", create_entry);
    route.post("/erp/financeiro/lancamentos/{id}/estornos", reverse_entry);
    route.post("/erp/financeiro/transferencias", transfer);
    route.patch("/erp/financeiro/configuracoes", update_fiscal_profile);
    route.get("/erp/financeiro/livro-caixa", show_book);
    route.get("/erp/financeiro/livro-caixa.csv", export_book);
}

#[derive(Debug, Serialize, laravel::db::FromRow)]
struct FiscalProfile {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: String,
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FinancePolicy::view, firm_id).await?;
    let accounts = finance::accounts(firm_id).await?;
    let categories = finance::categories(firm_id).await?;
    let mut entries = finance::entries(firm_id).await?;
    for entry in &mut entries {
        let Some(case_id) = entry.legal_case_id else {
            continue;
        };
        if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
            entry.case_reference = Some("Processo restrito".to_owned());
            continue;
        }
        let legal_case = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .first()
            .await?;
        let Some(legal_case) = legal_case else {
            entry.case_reference = Some("Processo restrito".to_owned());
            continue;
        };
        if LegalCasePolicy::view(&user, &legal_case).await {
            SealedCaseView::record(user.id, &legal_case, "finance_entry").await?;
            let text = legal_case.text();
            entry.case_reference = Some(text.case_number.unwrap_or(text.title));
        } else {
            entry.case_reference = Some("Processo restrito".to_owned());
        }
    }
    let fiscal = db::query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm_id}")
        .select_as::<FiscalProfile>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
    let personal_expense_warning = fiscal.legal_form == "autonomo_pf";
    Ok(inertia::render(
        "Erp/Finance/Index",
        props! {
            firm => ctx.firm,
            accounts => accounts,
            categories => categories,
            entries => entries,
            fiscal => fiscal,
            personal_expense_warning => personal_expense_warning,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct AccountInput {
    kind: String,
    #[validate(required.message("Informe o nome da conta."), max_length(100))]
    name: String,
    bank_code: Option<String>,
    branch: Option<String>,
    account_number: Option<String>,
    opening_balance_brl: String,
    opened_on: String,
}

async fn create_account(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: AccountInput = request.validate().await?;
    let opening_balance_cents = finance::parse_brl_cents(&input.opening_balance_brl);
    let account_number = input
        .account_number
        .as_deref()
        .filter(|number| !number.trim().is_empty());
    if !["banco", "caixa", "transitoria_terceiros"].contains(&input.kind.as_str())
        || opening_balance_cents.is_none()
        || !valid_date(&input.opened_on)
        || account_number.is_some_and(|number| {
            number.is_empty() || number.len() > 80 || !number.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(field_error(
            "opening_balance_brl",
            "Confira os dados da conta e informe o saldo no formato brasileiro.",
        ));
    }
    let id = finance::create_account(
        ctx.firm.id,
        finance::NewAccount {
            kind: &input.kind,
            name: input.name.trim(),
            bank_code: input.bank_code.as_deref(),
            branch: input.branch.as_deref(),
            account_number,
            opening_balance_cents: opening_balance_cents.expect("balance validated above"),
            opened_on: &input.opened_on,
        },
    )
    .await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "finance.account.created",
        Some("FinanceAccount"),
        Some(id),
        json!({"kind": input.kind}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn deactivate_account(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    finance::deactivate_account(ctx.firm.id, id).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "finance.account.deactivated",
        Some("FinanceAccount"),
        Some(id),
        json!({}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct CategoryInput {
    #[validate(required, max_length(80))]
    code: String,
    #[validate(required, max_length(100))]
    name: String,
    nature: String,
}

async fn create_category(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: CategoryInput = request.validate().await?;
    if ![
        "receita",
        "despesa",
        "passivo_terceiros",
        "retirada_socio",
        "transferencia",
        "despesa_pessoal",
    ]
    .contains(&input.nature.as_str())
        || !input
            .code
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
    {
        return Err(field_error(
            "nature",
            "Selecione uma natureza e um código estável válido.",
        ));
    }
    finance::create_category(ctx.firm.id, &input.code, input.name.trim(), &input.nature).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "finance.category.created",
        Some("FinanceCategory"),
        None,
        json!({"nature": input.nature}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct UpdateCategoryInput {
    #[validate(required, max_length(100))]
    name: String,
    active: bool,
    nature: String,
}

async fn update_category(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    let input: UpdateCategoryInput = request.validate().await?;
    if ![
        "receita",
        "despesa",
        "passivo_terceiros",
        "retirada_socio",
        "transferencia",
        "despesa_pessoal",
    ]
    .contains(&input.nature.as_str())
    {
        return Err(field_error("nature", "Selecione uma natureza válida."));
    }
    finance::update_category(ctx.firm.id, id, input.name.trim(), input.active, &input.nature).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "finance.category.updated",
        Some("FinanceCategory"),
        Some(id),
        json!({}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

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
}

#[laravel::input]
#[validate(authenticated)]
struct EntryTargets {
    account_id: Option<Value>,
    category_id: Option<Value>,
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
}

async fn create_entry(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let EntryTargets {
        account_id,
        category_id,
        contact_id,
        legal_case_id,
    } = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(id) = target_id(account_id.as_ref()) {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    if let Some(id) = target_id(category_id.as_ref()) {
        ensure_exists(firm_id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(contact_id.as_ref()) {
        ensure_exists(firm_id, "contacts", id).await?;
    }
    if let Some(id) = target_id(legal_case_id.as_ref()) {
        ensure_exists(firm_id, "legal_cases", id).await?;
    }
    let input: EntryInput = request.validate().await?;
    let amount_cents = finance::parse_brl_cents(&input.amount_brl).filter(|amount| *amount > 0);
    if amount_cents.is_none()
        || !["entrada", "saida"].contains(&input.direction.as_str())
        || !valid_date(&input.occurred_on)
        || !valid_competence_month(&input.competence_month)
    {
        return Err(field_error(
            "amount_brl",
            "Informe um valor em reais no formato brasileiro e datas válidas.",
        ));
    }
    if let Some(case_id) = input.legal_case_id {
        let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if !LegalCasePolicy::view(&user, &legal_case).await {
            return Err(laravel::abort(404));
        }
        SealedCaseView::record(user.id, &legal_case, "finance_entry_link").await?;
    }
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id: input.account_id,
            category_id: input.category_id,
            amount_cents: amount_cents.expect("amount validated above"),
            direction: &input.direction,
            occurred_on: &input.occurred_on,
            competence_month: &input.competence_month,
            description: input.description.trim(),
            contact_id: input.contact_id,
            legal_case_id: input.legal_case_id,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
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

async fn reverse_entry(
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

async fn transfer(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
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
    let amount_cents = finance::parse_brl_cents(&input.amount_brl).filter(|amount| *amount > 0);
    if input.from_account_id == input.to_account_id
        || amount_cents.is_none()
        || !valid_date(&input.occurred_on)
        || !valid_competence_month(&input.competence_month)
    {
        return Err(field_error(
            "amount_brl",
            "Selecione contas diferentes, valor em reais válido e datas válidas.",
        ));
    }
    let _group_id = finance::transfer(
        firm_id,
        finance::NewTransfer {
            from_account: input.from_account_id,
            to_account: input.to_account_id,
            amount_cents: amount_cents.expect("amount validated above"),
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

#[laravel::input]
#[validate(authenticated)]
struct FiscalInput {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: Option<String>,
}

async fn update_fiscal_profile(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: FiscalInput = request.validate().await?;
    if !["autonomo_pf", "sociedade", "sociedade_unipessoal"].contains(&input.legal_form.as_str())
        || !["simples_nacional", "lucro_presumido", "lucro_real", "carne_leao"].contains(&input.tax_regime.as_str())
    {
        return Err(field_error(
            "tax_regime",
            "Confira a forma jurídica, regime tributário e reconhecimento de receita.",
        ));
    }
    if (input.tax_regime == "carne_leao") != (input.legal_form == "autonomo_pf") {
        return Err(field_error(
            "tax_regime",
            "Carnê-Leão só pode ser usado por advogado autônomo (PF).",
        ));
    }
    let revenue_recognition = if input.legal_form == "autonomo_pf" {
        "caixa"
    } else {
        input
            .revenue_recognition
            .as_deref()
            .unwrap_or(match input.tax_regime.as_str() {
                "lucro_real" => "competencia",
                _ => "caixa",
            })
    };
    let explicit_recognition_override = input.revenue_recognition.is_some() && input.legal_form != "autonomo_pf";
    if !["caixa", "competencia"].contains(&revenue_recognition) {
        return Err(field_error(
            "revenue_recognition",
            "Selecione uma forma de reconhecimento válida.",
        ));
    }
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?;
        if explicit_recognition_override {
            tx.query("SET LOCAL actaz.finance_recognition_override = 'on'")
                .statement()
                .await?;
        }
        db::query!(
            tx,
            "UPDATE firms SET legal_form = {input.legal_form}, tax_regime = {input.tax_regime},
                revenue_recognition = {revenue_recognition}, updated_at = now()
            WHERE id = {firm_id}"
        )
        .update()
        .await?;
        Ok(())
    })
    .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        "finance.fiscal_profile.updated",
        Some("Firm"),
        Some(firm_id),
        json!({"kind": input.tax_regime}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::query]
struct BookFilters {
    from: String,
    until: String,
}

async fn show_book(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    let filters = request.query::<BookFilters>().await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let receipts_total = finance::checked_total(&rows, "entrada").ok_or_else(|| laravel::abort(500))?;
    let payments_total = finance::checked_total(&rows, "saida").ok_or_else(|| laravel::abort(500))?;
    Ok(inertia::render(
        "Erp/Finance/Book",
        props! {
            firm => ctx.firm,
            filters => json!({"from": filters.from, "until": filters.until}),
            rows => rows,
            receipts_total => receipts_total,
            payments_total => payments_total,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn export_book(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    let filters = request.query::<BookFilters>().await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let mut csv = format!(
        "{},{},{},{}\r\n",
        csv_text_cell("categoria"),
        csv_text_cell("codigo"),
        csv_text_cell("direcao"),
        csv_text_cell("total_centavos")
    );
    for row in &rows {
        csv.push_str(&format!(
            "{},{},{},{}\r\n",
            csv_text_cell(&row.category_name),
            csv_text_cell(&row.category_code),
            csv_text_cell(&row.direction),
            row.total_cents
        ));
    }
    let receipts_total = finance::checked_total(&rows, "entrada").ok_or_else(|| laravel::abort(500))?;
    let payments_total = finance::checked_total(&rows, "saida").ok_or_else(|| laravel::abort(500))?;
    csv.push_str(&format!(
        "{},{},,{}\r\n{},{},,{}\r\n",
        csv_text_cell("TOTAL DE ENTRADAS"),
        csv_text_cell(""),
        receipts_total,
        csv_text_cell("TOTAL DE SAÍDAS"),
        csv_text_cell(""),
        payments_total
    ));
    Ok(Download::new("livro-caixa.csv", csv.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

pub fn csv_text_cell(value: &str) -> String {
    let needs_prefix = value
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r'));
    let escaped = if needs_prefix {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", escaped.replace('"', "\"\""))
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(id) => id.parse().ok(),
        _ => None,
    }
}

fn validate_book_filters(filters: &BookFilters) -> laravel::Result<()> {
    if !valid_month(&filters.from) || !valid_month(&filters.until) || filters.from > filters.until {
        return Err(field_error("from", "Informe um intervalo mensal válido."));
    }
    Ok(())
}

async fn ensure_exists(firm_id: i64, table: &'static str, id: i64) -> laravel::Result<()> {
    let found = match table {
        "finance_accounts" => !db::query!("SELECT id FROM finance_accounts WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_categories" => {
            !db::query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "finance_entries" => !db::query!("SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "legal_cases" => !db::query!("SELECT id FROM legal_cases WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        _ => false,
    };
    if found { Ok(()) } else { Err(laravel::abort(404)) }
}

fn valid_date(value: &str) -> bool {
    let Some((year, month, day)) = parse_date_parts(value) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=days).contains(&day)
}
fn valid_month(value: &str) -> bool {
    let Some((year, month)) = value.split_once('-') else {
        return false;
    };
    year.len() == 4
        && year.bytes().all(|digit| digit.is_ascii_digit())
        && month.len() == 2
        && month.parse::<u8>().is_ok_and(|month| (1..=12).contains(&month))
}
fn valid_competence_month(value: &str) -> bool {
    value.ends_with("-01") && valid_date(value)
}
fn parse_date_parts(value: &str) -> Option<(u32, u32, u32)> {
    let mut parts = value.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    Some((year.parse().ok()?, month.parse().ok()?, day.parse().ok()?))
}
