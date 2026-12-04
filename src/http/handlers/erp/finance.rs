//! Finance routes for rule 8, rule 20's minimum Livro-Caixa export, rules 21 and 22.
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User, record_activity};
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
    let entries = finance::entries(firm_id).await?;
    let fiscal = db::query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm_id}")
        .select_as::<FiscalProfile>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(inertia::render(
        "Erp/Finance/Index",
        props! {
            firm => ctx.firm,
            accounts => accounts,
            categories => categories,
            entries => entries,
            fiscal => fiscal,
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
    opening_balance_cents: i64,
    opened_on: String,
}

async fn create_account(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: AccountInput = request.validate().await?;
    if !["banco", "caixa", "transitoria_terceiros"].contains(&input.kind.as_str())
        || input.opening_balance_cents.unsigned_abs() > 1_000_000_000_000
        || !valid_date(&input.opened_on)
        || input.account_number.as_ref().is_some_and(|number| {
            number.len() > 80 || number.len() < 4 || !number.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(field_error(
            "name",
            "Confira os dados da conta e informe o saldo em centavos dentro do limite.",
        ));
    }
    let id = finance::create_account(
        ctx.firm.id,
        finance::NewAccount {
            kind: &input.kind,
            name: input.name.trim(),
            bank_code: input.bank_code.as_deref(),
            branch: input.branch.as_deref(),
            account_number: input.account_number.as_deref(),
            opening_balance_cents: input.opening_balance_cents,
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
    ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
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
    ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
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
    amount_cents: i64,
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
    account_id: Option<i64>,
    category_id: Option<i64>,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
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
    if let Some(id) = account_id {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    if let Some(id) = category_id {
        ensure_exists(firm_id, "finance_categories", id).await?;
    }
    if let Some(id) = contact_id {
        ensure_exists(firm_id, "contacts", id).await?;
    }
    if let Some(id) = legal_case_id {
        ensure_exists(firm_id, "legal_cases", id).await?;
    }
    let input: EntryInput = request.validate().await?;
    if !(1..=1_000_000_000_000).contains(&input.amount_cents)
        || !["entrada", "saida"].contains(&input.direction.as_str())
        || !valid_date(&input.occurred_on)
        || !valid_competence_month(&input.competence_month)
    {
        return Err(field_error(
            "amount_cents",
            "Informe valor positivo em centavos e datas válidas.",
        ));
    }
    let id = finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id: input.account_id,
            category_id: input.category_id,
            amount_cents: input.amount_cents,
            direction: &input.direction,
            occurred_on: &input.occurred_on,
            competence_month: &input.competence_month,
            description: input.description.trim(),
            contact_id: input.contact_id,
            legal_case_id: input.legal_case_id,
            created_by: ctx.membership.id,
        },
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        "finance.entry.created",
        Some("FinanceEntry"),
        Some(id),
        json!({"kind": input.direction}),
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
    ensure_exists(ctx.firm.id, "finance_entries", id).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: ReversalInput = request.validate().await?;
    if !valid_date(&input.occurred_on) {
        return Err(field_error("occurred_on", "Informe uma data válida."));
    }
    let reversal_id = finance::reverse_entry(
        ctx.firm.id,
        id,
        input.reason.trim(),
        ctx.membership.id,
        &input.occurred_on,
    )
    .await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "finance.entry.reversed",
        Some("FinanceEntry"),
        Some(reversal_id),
        json!({"reverses_entry_id": id}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct TransferInput {
    from_account_id: i64,
    to_account_id: i64,
    amount_cents: i64,
    occurred_on: String,
    competence_month: String,
    #[validate(required, max_length(140))]
    description: String,
}

#[laravel::input]
#[validate(authenticated)]
struct TransferTargets {
    from_account_id: Option<i64>,
    to_account_id: Option<i64>,
}

async fn transfer(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let TransferTargets {
        from_account_id,
        to_account_id,
    } = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(id) = from_account_id {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    if let Some(id) = to_account_id {
        ensure_exists(firm_id, "finance_accounts", id).await?;
    }
    let input: TransferInput = request.validate().await?;
    if input.from_account_id == input.to_account_id
        || !(1..=1_000_000_000_000).contains(&input.amount_cents)
        || !valid_date(&input.occurred_on)
        || !valid_competence_month(&input.competence_month)
    {
        return Err(field_error(
            "amount_cents",
            "Selecione contas diferentes, valor positivo e datas válidas.",
        ));
    }
    finance::transfer(
        firm_id,
        finance::NewTransfer {
            from_account: input.from_account_id,
            to_account: input.to_account_id,
            amount_cents: input.amount_cents,
            occurred_on: &input.occurred_on,
            competence_month: &input.competence_month,
            description: input.description.trim(),
            created_by: ctx.membership.id,
        },
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        "finance.transfer.created",
        Some("FinanceTransfer"),
        None,
        json!({"kind": "transferencia"}),
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct FiscalInput {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: String,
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
        || !["caixa", "competencia"].contains(&input.revenue_recognition.as_str())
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
    if input.legal_form == "autonomo_pf" && input.revenue_recognition != "caixa" {
        return Err(field_error(
            "revenue_recognition",
            "Para advogado autônomo, o reconhecimento de receita é fixo pelo regime de caixa.",
        ));
    }
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE firms SET legal_form = {input.legal_form}, tax_regime = {input.tax_regime}
            WHERE id = {firm_id}"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "UPDATE firms SET revenue_recognition = {input.revenue_recognition}, updated_at = now()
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

async fn show_book(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<BookFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let receipts_total = rows
        .iter()
        .filter(|row| row.direction == "entrada")
        .map(|row| row.total_cents)
        .sum::<i64>();
    let payments_total = rows
        .iter()
        .filter(|row| row.direction == "saida")
        .map(|row| row.total_cents)
        .sum::<i64>();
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

async fn export_book(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<BookFilters>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let mut csv = String::from("categoria,codigo,direcao,total_centavos\r\n");
    let mut receipts_total = 0_i64;
    let mut payments_total = 0_i64;
    for row in rows {
        if row.direction == "entrada" {
            receipts_total += row.total_cents;
        } else {
            payments_total += row.total_cents;
        }
        csv.push_str(&format!(
            "\"{}\",\"{}\",\"{}\",{}\r\n",
            row.category_name.replace('"', "\"\""),
            row.category_code,
            row.direction,
            row.total_cents
        ));
    }
    csv.push_str(&format!(
        "\"TOTAL DE ENTRADAS\",,,{receipts_total}\r\n\"TOTAL DE SAÍDAS\",,,{payments_total}\r\n"
    ));
    Ok(Download::new("livro-caixa.csv", csv.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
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
