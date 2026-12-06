//! Finance routes for rule 8, rule 20's minimum Livro-Caixa export, rules 21 and 22.
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Download, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, str::FromStr};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::sod::{self, SodRule};
use crate::services::{bank_reconciliation, crm_funnel::field_error, finance, finance_books, finance_collection};

const PATH: &str = "/erp/financeiro";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/contas", create_account);
    route.patch("/erp/financeiro/contas/{id}", deactivate_account);
    route.post("/erp/financeiro/contas/{id}/reativar", reactivate_account);
    route.post("/erp/financeiro/categorias", create_category);
    route.patch("/erp/financeiro/categorias/{id}", update_category);
    route.post("/erp/financeiro/lancamentos", create_entry);
    route.post("/erp/financeiro/lancamentos/{id}/estornos", reverse_entry);
    route.post("/erp/financeiro/transferencias", transfer);
    route.patch("/erp/financeiro/configuracoes", update_fiscal_profile);
    route.get("/erp/financeiro/livro-caixa", show_book);
    route.get("/erp/financeiro/livro-caixa.csv", export_book);
    route.get("/erp/financeiro/titulos", title_index);
    route.get("/erp/financeiro/fluxo-de-caixa", cash_flow_index);
    route.get("/erp/financeiro/fluxo-de-caixa.csv", export_cash_flow);
    route.get("/erp/financeiro/inadimplencia", aging_index);
    route.get("/erp/financeiro/indices", economic_indices_index);
    route.post("/erp/financeiro/indices", save_economic_index);
    route.post("/erp/financeiro/titulos/{id}/encargos", save_title_charges);
    route.get("/erp/financeiro/titulos/{id}/encargos", preview_title_charges);
    route.post("/erp/financeiro/titulos/{id}/lembretes", save_title_reminders);
    route.get("/erp/financeiro/titulos.csv", export_titles);
    route.post("/erp/financeiro/titulos", create_title);
    route.post("/erp/financeiro/titulos/{id}/baixas", settle_title);
    route.post("/erp/financeiro/baixas/{id}/estornos", undo_title_settlement);
    route.post("/erp/financeiro/titulos/{id}/cancelamentos", cancel_title);
    route.get("/erp/financeiro/conciliacao", reconciliation_index);
    route.get("/erp/financeiro/conciliacao/importacoes/{id}", reconciliation_import);
    route.post("/erp/financeiro/conciliacao/importacoes", import_statement);
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/conciliar",
        confirm_reconciliation,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/lancamento",
        create_reconciliation_entry,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/ignorar",
        ignore_reconciliation_line,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/reativar",
        unignore_reconciliation_line,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/desfazer",
        unmatch_reconciliation_line,
    );
}

struct TitleFilters {
    kind: Option<String>,
    status: Option<String>,
    overdue: Option<bool>,
    due_from: Option<String>,
    due_until: Option<String>,
    category_id: Option<i64>,
    contact_id: Option<i64>,
}

#[laravel::query]
struct TitleFilterTargets {
    kind: Option<Value>,
    status: Option<Value>,
    overdue: Option<Value>,
    due_from: Option<Value>,
    due_until: Option<Value>,
    category_id: Option<Value>,
    contact_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleInput {
    kind: String,
    category_id: i64,
    default_account_id: Option<i64>,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    description: String,
    document_number: Option<String>,
    issued_on: String,
    due_on: String,
    competence_month: String,
    amount_brl: String,
    installments: u8,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleTargets {
    category_id: Option<Value>,
    default_account_id: Option<Value>,
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleSettlementInput {
    account_id: i64,
    principal_brl: String,
    acrescimo_brl: String,
    desconto_brl: String,
    paid_on: String,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleSettlementTargets {
    account_id: Option<Value>,
}

#[laravel::input]
struct TitleCancellationInput {
    reason: String,
}

#[laravel::query]
struct CashFlowFilters {
    from: Option<String>,
    until: Option<String>,
    grouping: Option<String>,
    account_id: Option<i64>,
}

#[laravel::query]
struct CashFlowTargets {
    from: Option<Value>,
    until: Option<Value>,
    grouping: Option<Value>,
    account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct EconomicIndexInput {
    id: Option<i64>,
    series: String,
    month: String,
    rate_ppm: String,
}

#[laravel::input]
#[validate(authenticated)]
struct EconomicIndexTarget {
    id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleChargeInput {
    multa_bps: i32,
    encargos_mode: String,
    contratual_monthly_bps: Option<i32>,
    confirm_warning: bool,
}

#[laravel::input]
#[validate(authenticated)]
struct TitleRemindersInput {
    offsets: Vec<i16>,
    channels: Vec<String>,
    timezone: String,
}

#[laravel::query]
struct ChargePreviewQuery {
    paid_on: Option<String>,
    principal_cents: Option<String>,
}

async fn title_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let (kind, filters) = title_filters(&request, ctx.firm.id).await?;
    let kind = kind.as_str();
    let mut titles = masked_titles(&user, ctx.firm.id, kind).await?;
    apply_title_filters(&mut titles, &filters);
    let accounts = finance::accounts(ctx.firm.id).await?;
    let categories = finance::categories(ctx.firm.id).await?;
    let settlements = finance::title_settlements(ctx.firm.id, kind).await?;
    let charge_settings = finance_collection::charge_settings(ctx.firm.id).await?;
    let reminders = finance_collection::reminders_for_titles(ctx.firm.id).await?;
    let charge_previews = if kind == "receber" {
        finance_collection::charge_previews(ctx.firm.id, &titles, laravel::now().in_tz("America/Sao_Paulo")?.date())
            .await?
    } else {
        Vec::new()
    };
    let preview_date = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let open_total = titles
        .iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"))
        .filter_map(|title| title.outstanding_cents.parse::<i128>().ok())
        .sum::<i128>()
        .to_string();
    let overdue_total = titles
        .iter()
        .filter(|title| title.overdue)
        .filter_map(|title| title.outstanding_cents.parse::<i128>().ok())
        .sum::<i128>()
        .to_string();
    let period = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let paid_total = settlements
        .iter()
        .filter(|row| {
            !row.reversed
                && row.paid_on.starts_with(&period[..7])
                && titles.iter().any(|title| title.id == row.title_id)
        })
        .filter_map(|row| row.entry_amount_cents.parse::<i128>().ok())
        .sum::<i128>()
        .to_string();
    Ok(inertia::render(
        "Erp/Finance/Titles",
        props! {
            firm => ctx.firm,
            kind => kind,
            filters => json!({"status":filters.status,"overdue":filters.overdue,"due_from":filters.due_from,
                "due_until":filters.due_until,"category_id":filters.category_id,"contact_id":filters.contact_id}),
            accounts => accounts,
            categories => categories,
            titles => titles,
            settlements => settlements,
            charge_settings => charge_settings,
            reminders => reminders,
            charge_previews => charge_previews,
            preview_date => preview_date,
            collection_note => "Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados (CED arts. 52–54). Antes de cobrança judicial, é necessário renunciar ao mandato.",
            totals => json!({"open_cents":open_total,"overdue_cents":overdue_total,"paid_period_cents":paid_total}),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn cash_flow_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let raw: CashFlowTargets = request.query().await?;
    let account_id = target_id(raw.account_id.as_ref());
    if let Some(id) = account_id {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let filters = request.query::<CashFlowFilters>().await?;
    let (from, until) = validate_cash_flow_range(filters.from, filters.until)?;
    let grouping = filters
        .grouping
        .as_deref()
        .filter(|g| matches!(*g, "day" | "week" | "month"))
        .unwrap_or("day");
    let rows = finance_collection::cash_flow(ctx.firm.id, &from, &until, grouping, account_id).await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    Ok(inertia::render(
        "Erp/Finance/CashFlow",
        props! { firm => ctx.firm, rows, accounts,
        filters => json!({"from":from,"until":until,"grouping":grouping,"account_id":account_id}) },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn export_cash_flow(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let raw: CashFlowTargets = request.query().await?;
    let account_id = target_id(raw.account_id.as_ref());
    if let Some(id) = account_id {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    let filters = request.query::<CashFlowFilters>().await?;
    let (from, until) = validate_cash_flow_range(filters.from, filters.until)?;
    let grouping = filters
        .grouping
        .as_deref()
        .filter(|g| matches!(*g, "day" | "week" | "month"))
        .unwrap_or("day");
    let rows = finance_collection::cash_flow(ctx.firm.id, &from, &until, grouping, account_id).await?;
    let row_count = rows.len();
    let mut csv = vec!["periodo,bucket,realizado_entrada_centavos,realizado_saida_centavos,projetado_entrada_centavos,projetado_saida_centavos,despesa_pessoal_centavos,saldo_corrente_centavos".to_owned()];
    csv.extend(rows.into_iter().map(|row| {
        format!(
            "{},{},{},{},{},{},{},{}",
            csv_text_cell(&row.period),
            csv_text_cell(&row.bucket),
            row.realized_in_cents,
            row.realized_out_cents,
            row.projected_in_cents,
            row.projected_out_cents,
            row.personal_expense_cents,
            row.running_balance_cents
        )
    }));
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "finance_cash_flow_csv", row_count).await?;
    Ok(
        Download::new("fluxo-de-caixa.csv", (csv.join("\r\n") + "\r\n").into_bytes())
            .content_type("text/csv; charset=utf-8")
            .with_headers([
                ("cache-control", "private, no-store"),
                ("x-content-type-options", "nosniff"),
            ])
            .into_response(),
    )
}

async fn aging_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let mut rows = finance_collection::aging(ctx.firm.id, today).await?;
    let mut totals = BTreeMap::<String, i128>::new();
    for row in &mut rows {
        *totals.entry(row.bucket.clone()).or_default() += row.outstanding_cents.parse::<i128>().unwrap_or(0);
        if let Some(case_id) = row.legal_case_id {
            if let Some(reference) = visible_case_reference(&user, ctx.firm.id, case_id).await? {
                row.case_reference = Some(reference);
            } else {
                row.description = "Processo restrito".into();
                row.case_reference = Some("Processo restrito".into());
                row.client_name = Some("Processo restrito".into());
                row.title_id = None;
                row.contact_id = None;
                row.legal_case_id = None;
            }
        }
    }
    let totals: BTreeMap<String, String> = totals
        .into_iter()
        .map(|(bucket, total)| (bucket, total.to_string()))
        .collect();
    Ok(inertia::render(
        "Erp/Finance/Aging",
        props! { firm => ctx.firm, rows, totals, today => today.to_string() },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn economic_indices_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let can_manage = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let indices = finance_collection::indices(ctx.firm.id).await?;
    Ok(inertia::render(
        "Erp/Finance/Indices",
        props! { firm => ctx.firm, indices, can_manage,
        bacen_notice => "Importação da série Bacen SGS prevista para M7." },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn save_economic_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let target: EconomicIndexTarget = request.parse()?;
    if let Some(id) = target_id(target.id.as_ref()) {
        ensure_exists(ctx.firm.id, "economic_indices", id).await?;
    }
    let input: EconomicIndexInput = request.parse()?;
    let rate_ppm = input
        .rate_ppm
        .parse::<i64>()
        .map_err(|_| field_error("rate_ppm", "Informe uma taxa inteira válida."))?;
    finance_collection::save_index(ctx.firm.id, input.id, &input.series, &input.month, rate_ppm, user.id).await?;
    Ok(Redirect::to("/erp/financeiro/indices"))
}

async fn save_title_charges(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let input: TitleChargeInput = request.parse()?;
    finance_collection::save_charges(
        ctx.firm.id,
        id,
        input.multa_bps,
        &input.encargos_mode,
        input.contratual_monthly_bps,
        input.confirm_warning,
        user.id,
    )
    .await?;
    Ok(Redirect::to("/erp/financeiro/titulos?kind=receber"))
}

async fn save_title_reminders(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let input: TitleRemindersInput = request.parse()?;
    finance_collection::save_reminders(
        ctx.firm.id,
        id,
        &input.offsets,
        &input.channels,
        &input.timezone,
        user.id,
    )
    .await?;
    Ok(Redirect::to("/erp/financeiro/titulos?kind=receber"))
}

async fn preview_title_charges(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let query = request.query::<ChargePreviewQuery>().await?;
    let Some(principal_cents) = query.principal_cents.and_then(|value| value.parse::<i64>().ok()) else {
        return Err(field_error("principal_brl", "Informe o valor principal."));
    };
    let paid_on = query
        .paid_on
        .ok_or_else(|| field_error("paid_on", "Informe a data de pagamento."))?;
    let paid_on = Date::from_str(&paid_on).map_err(|_| field_error("paid_on", "Informe uma data válida."))?;
    let preview = finance_collection::charge_preview_for_title(ctx.firm.id, id, principal_cents, paid_on).await?;
    Ok(Json(preview)
        .with_headers([("cache-control", "private, no-store")])
        .into_response())
}

fn validate_cash_flow_range(from: Option<String>, until: Option<String>) -> laravel::Result<(String, String)> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let lower = today
        .checked_add((-12).months())
        .map_err(|_| field_error("from", "Intervalo inválido."))?;
    let upper = today
        .checked_add(12.months())
        .map_err(|_| field_error("until", "Intervalo inválido."))?;
    let from = from.unwrap_or_else(|| today.checked_sub(30.days()).unwrap_or(today).to_string());
    let until = until.unwrap_or_else(|| today.checked_add(90.days()).unwrap_or(today).to_string());
    let parsed_from = Date::from_str(&from).map_err(|_| field_error("from", "Informe uma data válida."))?;
    let parsed_until = Date::from_str(&until).map_err(|_| field_error("until", "Informe uma data válida."))?;
    if parsed_from < lower
        || parsed_until > upper
        || parsed_from > parsed_until
        || !matches!(from.len(), 10)
        || from.len() != until.len()
    {
        return Err(field_error(
            "from",
            "Use um intervalo de até 12 meses antes e depois da data atual.",
        ));
    }
    Ok((from, until))
}

async fn export_titles(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let (kind, filters) = title_filters(&request, ctx.firm.id).await?;
    let mut titles = masked_titles(&user, ctx.firm.id, &kind).await?;
    apply_title_filters(&mut titles, &filters);
    let row_count = titles.len();
    let mut csv = vec!["id,tipo,categoria,descricao,documento,vencimento,competencia,valor_centavos,pago_centavos,saldo_centavos,status,contato,processo".to_owned()];
    for title in titles {
        csv.push(format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            title.id,
            csv_text_cell(&title.kind),
            csv_text_cell(&title.category_name),
            csv_text_cell(&title.description),
            csv_text_cell(title.document_number.as_deref().unwrap_or("")),
            title.due_on,
            title.competence_month,
            title.amount_cents,
            title.paid_cents,
            title.outstanding_cents,
            csv_text_cell(&title.status),
            csv_text_cell(title.contact_name.as_deref().unwrap_or("")),
            csv_text_cell(title.case_reference.as_deref().unwrap_or(""))
        ));
    }
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "finance_titles_csv", row_count).await?;
    let body = csv.join("\r\n") + "\r\n";
    Ok(Download::new("contas-financeiras.csv", body.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

async fn create_title(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: TitleTargets = request.parse()?;
    if let Some(id) = target_id(targets.category_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_categories", id).await?;
    }
    if let Some(id) = target_id(targets.default_account_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    }
    if let Some(id) = target_id(targets.contact_id.as_ref()) {
        ensure_exists(ctx.firm.id, "contacts", id).await?;
    }
    if let Some(id) = target_id(targets.legal_case_id.as_ref()) {
        ensure_exists(ctx.firm.id, "legal_cases", id).await?;
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(id)).await? {
            return Err(laravel::abort(404));
        }
    }
    let input: TitleInput = request.parse()?;
    let amount = finance::parse_brl_cents(&input.amount_brl);
    if !["pagar", "receber"].contains(&input.kind.as_str())
        || !(2..=60).contains(&input.installments) && input.installments != 1
        || input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .document_number
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 40)
        || amount.is_none_or(|value| value <= 0)
        || !valid_date(&input.issued_on)
        || !valid_date(&input.due_on)
        || !valid_competence_month(&input.competence_month)
    {
        return Err(field_error(
            "amount_brl",
            "Confira os dados do título e os valores no formato brasileiro.",
        ));
    }
    if amount.is_some_and(|value| value < i64::from(input.installments)) {
        return Err(field_error(
            "installments",
            "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.",
        ));
    }
    let member_id = finance_member_id(ctx.firm.id, user.id).await?;
    finance::create_titles(
        ctx.firm.id,
        finance::NewTitle {
            kind: &input.kind,
            category_id: input.category_id,
            default_account_id: input.default_account_id,
            contact_id: input.contact_id,
            legal_case_id: input.legal_case_id,
            description: input.description.trim(),
            document_number: input.document_number.as_deref(),
            issued_on: &input.issued_on,
            due_on: &input.due_on,
            competence_month: &input.competence_month,
            amount_cents: amount.unwrap(),
            installments: input.installments,
            created_by: member_id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("/erp/financeiro/titulos?kind={}", input.kind)))
}

async fn settle_title(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let kind = finance_title_kind(ctx.firm.id, id).await?;
    let targets: TitleSettlementTargets = request.parse()?;
    if let Some(account_id) = target_id(targets.account_id.as_ref()) {
        ensure_exists(ctx.firm.id, "finance_accounts", account_id).await?;
    }
    let input: TitleSettlementInput = request.parse()?;
    ensure_exists(ctx.firm.id, "finance_accounts", input.account_id).await?;
    let creator_user_id = db::query!(
        "SELECT fu.user_id FROM finance_titles t
         JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by
         WHERE t.firm_id = {ctx.firm.id} AND t.id = {id}"
    )
    .scalar::<i64>()
    .await?;
    sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id,
        SodRule::FinanceTitleSettle,
        "FinanceTitle",
        id,
    )
    .await?;
    let principal = finance::parse_brl_cents(&input.principal_brl);
    let extra = finance::parse_brl_cents(&input.acrescimo_brl);
    let discount = finance::parse_brl_cents(&input.desconto_brl);
    if principal.is_none_or(|value| value <= 0)
        || extra.is_none_or(|value| value < 0)
        || discount.is_none_or(|value| value < 0)
        || !valid_date(&input.paid_on)
    {
        return Err(field_error("principal_brl", "Informe valores válidos para a baixa."));
    }
    let member_id = finance_member_id(ctx.firm.id, user.id).await?;
    finance::settle_title(
        ctx.firm.id,
        id,
        finance::NewSettlement {
            account_id: input.account_id,
            principal_cents: principal.unwrap(),
            acrescimo_cents: extra.unwrap(),
            desconto_cents: discount.unwrap(),
            paid_on: &input.paid_on,
            created_by: member_id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("/erp/financeiro/titulos?kind={kind}")))
}

async fn undo_title_settlement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let settlement = db::query!("SELECT s.title_id,t.kind FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id WHERE s.firm_id={ctx.firm.id} AND s.id={id}")
        .select_one_as::<(i64,String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ensure_title_case_visible(&user, ctx.firm.id, settlement.0).await?;
    let member_id = finance_member_id(ctx.firm.id, user.id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    finance::undo_title_settlement(ctx.firm.id, id, member_id, user.id, &today).await?;
    Ok(Redirect::to(format!("/erp/financeiro/titulos?kind={}", settlement.1)))
}

async fn cancel_title(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let kind = finance_title_kind(ctx.firm.id, id).await?;
    let creator_user_id = db::query!(
        "SELECT fu.user_id FROM finance_titles t
         JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by
         WHERE t.firm_id = {ctx.firm.id} AND t.id = {id}"
    )
    .scalar::<i64>()
    .await?;
    sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id,
        SodRule::FinanceTitleSettle,
        "FinanceTitle",
        id,
    )
    .await?;
    if !db::query!(
        "SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={ctx.firm.id} AND finance_title_id={id}"
    )
    .select_as::<(i64,)>()
    .await?
    .is_empty()
    {
        return Err(field_error("reason", "Use o cancelamento do evento de honorários"));
    }
    let input: TitleCancellationInput = request.parse()?;
    if input.reason.trim().is_empty() || input.reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    finance::cancel_title(ctx.firm.id, id, input.reason.trim(), user.id).await?;
    Ok(Redirect::to(format!("/erp/financeiro/titulos?kind={kind}")))
}

async fn finance_title_kind(firm_id: i64, title_id: i64) -> laravel::Result<String> {
    db::query!("SELECT kind FROM finance_titles WHERE firm_id={firm_id} AND id={title_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn masked_titles(user: &User, firm_id: i64, kind: &str) -> laravel::Result<Vec<finance::FinanceTitle>> {
    let mut titles = finance::titles(firm_id, kind).await?;
    for title in &mut titles {
        let Some(case_id) = title.legal_case_id else { continue };
        if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
            title.case_reference = Some("Processo restrito".to_owned());
            title.description = "Processo restrito".to_owned();
            title.contact_name = Some("Processo restrito".to_owned());
            title.contact_id = None;
            title.document_number = None;
            continue;
        }
        let case = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .first()
            .await?;
        if let Some(case) = case {
            if LegalCasePolicy::view(user, &case).await {
                SealedCaseView::record(user.id, &case, "finance_title").await?;
                let text = case.text();
                title.case_reference = Some(text.case_number.unwrap_or(text.title));
            } else {
                title.case_reference = Some("Processo restrito".to_owned());
                title.description = "Processo restrito".to_owned();
                title.contact_name = Some("Processo restrito".to_owned());
                title.contact_id = None;
                title.document_number = None;
            }
        } else {
            title.case_reference = Some("Processo restrito".to_owned());
            title.description = "Processo restrito".to_owned();
            title.contact_name = Some("Processo restrito".to_owned());
            title.contact_id = None;
            title.document_number = None;
        }
    }
    Ok(titles)
}

async fn ensure_title_case_visible(user: &User, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let case_id =
        db::query!("SELECT legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = case_id {
        ensure_exists(firm_id, "legal_cases", case_id).await?;
        if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
            return Err(laravel::abort(404));
        }
    }
    Ok(())
}

async fn finance_member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id} AND active")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn title_filters(request: &Request, firm_id: i64) -> laravel::Result<(String, TitleFilters)> {
    let raw: TitleFilterTargets = request.query().await?;
    let category_id = target_id(raw.category_id.as_ref());
    let contact_id = target_id(raw.contact_id.as_ref());
    if let Some(id) = category_id {
        ensure_exists(firm_id, "finance_categories", id).await?;
    }
    if let Some(id) = contact_id {
        ensure_exists(firm_id, "contacts", id).await?;
    }
    if raw_target_is_present(raw.category_id.as_ref()) && category_id.is_none() {
        return Err(field_error("category_id", "Informe uma categoria válida."));
    }
    if raw_target_is_present(raw.contact_id.as_ref()) && contact_id.is_none() {
        return Err(field_error("contact_id", "Informe um contato válido."));
    }
    let kind = raw_filter_text(raw.kind.as_ref(), "kind")?;
    let status = raw_filter_text(raw.status.as_ref(), "status")?;
    let due_from = raw_filter_text(raw.due_from.as_ref(), "due_from")?;
    let due_until = raw_filter_text(raw.due_until.as_ref(), "due_until")?;
    let overdue = match raw_filter_text(raw.overdue.as_ref(), "overdue")?.as_deref() {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return Err(field_error("overdue", "Selecione um filtro de vencimento válido.")),
    };
    let filters = TitleFilters {
        kind,
        status,
        overdue,
        due_from,
        due_until,
        category_id,
        contact_id,
    };
    let kind = filters.kind.as_deref().unwrap_or("pagar");
    if !["pagar", "receber"].contains(&kind) {
        return Err(field_error("kind", "Selecione contas a pagar ou a receber."));
    }
    validate_title_filters(&filters)?;
    Ok((kind.to_owned(), filters))
}

fn raw_filter_text(value: Option<&Value>, field: &str) -> laravel::Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(field_error(field, "Informe um valor válido para este filtro.")),
    }
}

fn raw_target_is_present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
}

fn validate_title_filters(filters: &TitleFilters) -> laravel::Result<()> {
    if filters
        .status
        .as_deref()
        .is_some_and(|value| !["aberto", "parcial", "quitado", "cancelado"].contains(&value))
        || filters.due_from.as_deref().is_some_and(|value| !valid_date(value))
        || filters.due_until.as_deref().is_some_and(|value| !valid_date(value))
        || filters
            .due_from
            .as_ref()
            .zip(filters.due_until.as_ref())
            .is_some_and(|(from, until)| from > until)
    {
        return Err(field_error("due_from", "Confira os filtros de vencimento."));
    }
    Ok(())
}

fn apply_title_filters(titles: &mut Vec<finance::FinanceTitle>, filters: &TitleFilters) {
    titles.retain(|title| {
        filters.status.as_deref().is_none_or(|status| title.status == status)
            && filters.overdue.is_none_or(|overdue| title.overdue == overdue)
            && filters
                .due_from
                .as_deref()
                .is_none_or(|from| title.due_on.as_str() >= from)
            && filters
                .due_until
                .as_deref()
                .is_none_or(|until| title.due_on.as_str() <= until)
            && filters.category_id.is_none_or(|category| title.category_id == category)
            && filters
                .contact_id
                .is_none_or(|contact| title.contact_id == Some(contact))
    });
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
            entry.description = "Processo restrito".to_owned();
            entry.reversal_reason = Some("Processo restrito".to_owned());
            continue;
        }
        let legal_case = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .first()
            .await?;
        let Some(legal_case) = legal_case else {
            entry.case_reference = Some("Processo restrito".to_owned());
            entry.description = "Processo restrito".to_owned();
            entry.reversal_reason = Some("Processo restrito".to_owned());
            continue;
        };
        if LegalCasePolicy::view(&user, &legal_case).await {
            SealedCaseView::record(user.id, &legal_case, "finance_entry").await?;
            let text = legal_case.text();
            entry.case_reference = Some(text.case_number.unwrap_or(text.title));
        } else {
            entry.case_reference = Some("Processo restrito".to_owned());
            entry.description = "Processo restrito".to_owned();
            entry.reversal_reason = Some("Processo restrito".to_owned());
        }
    }
    let fiscal = db::query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm_id}")
        .select_as::<FiscalProfile>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
    let personal_expense_warning = fiscal.legal_form == "autonomo_pf";
    let client_fund_overdue_count = crate::services::client_funds::receipts(firm_id)
        .await?
        .iter()
        .filter(|receipt| matches!(receipt.deadline_status.as_str(), "atencao" | "critico"))
        .count();
    Ok(inertia::render(
        "Erp/Finance/Index",
        props! {
            firm => ctx.firm,
            accounts => accounts,
            categories => categories,
            entries => entries,
            fiscal => fiscal,
            personal_expense_warning => personal_expense_warning,
            client_fund_overdue_count => client_fund_overdue_count,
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
    finance::create_account(
        ctx.firm.id,
        finance::NewAccount {
            kind: &input.kind,
            name: input.name.trim(),
            bank_code: input.bank_code.as_deref(),
            branch: input.branch.as_deref(),
            account_number,
            opening_balance_cents: opening_balance_cents.expect("balance validated above"),
            opened_on: &input.opened_on,
            audit_user_id: user.id,
        },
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
    finance::deactivate_account(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn reactivate_account(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    finance::reactivate_account(ctx.firm.id, id, user.id).await?;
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
    finance::create_category(ctx.firm.id, &input.code, input.name.trim(), &input.nature, user.id).await?;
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
    finance::update_category(ctx.firm.id, id, input.name.trim(), input.active, &input.nature, user.id).await?;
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
    let visible_case = if let Some(id) = target_id(legal_case_id.as_ref()) {
        let legal_case = LegalCase::find_visible(user.id, firm_id, id).await?;
        if !LegalCasePolicy::view(&user, &legal_case).await {
            return Err(laravel::abort(404));
        }
        Some(legal_case)
    } else {
        None
    };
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
    if let Some(legal_case) = visible_case {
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
    finance::update_fiscal_profile(
        firm_id,
        &input.legal_form,
        &input.tax_regime,
        revenue_recognition,
        explicit_recognition_override,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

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

async fn reconciliation_import(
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

async fn visible_case_reference(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<Option<String>> {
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
            if let Some(case_id) = suggestion.legal_case_id {
                if let Some(reference) = visible_case_reference(user, firm_id, case_id).await? {
                    suggestion.case_reference = Some(reference);
                } else {
                    suggestion.description = "Processo restrito".to_owned();
                    suggestion.case_reference = Some("Processo restrito".to_owned());
                }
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

async fn reconciliation_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let filters = request.query::<ReconciliationFilters>().await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let month = db::query!("SELECT to_char(CURRENT_DATE, 'YYYY-MM')")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let selected_account_id = filters
        .account_id
        .or_else(|| accounts.iter().find(|account| account.active).map(|account| account.id));
    if let Some(account_id) = selected_account_id {
        ensure_exists(ctx.firm.id, "finance_accounts", account_id).await?;
    }
    let from = filters.from.as_deref().unwrap_or(&month);
    let until = filters.until.as_deref().unwrap_or(&month);
    if !valid_month(from) || !valid_month(until) || from > until {
        return Err(field_error("from", "Informe um intervalo mensal válido."));
    }
    let categories = finance::categories(ctx.firm.id).await?;
    let (pending, reconciled, ignored, summary) = if let Some(account_id) = selected_account_id {
        (
            bank_reconciliation::statement_lines_page(
                ctx.firm.id,
                account_id,
                "pendente",
                from,
                until,
                filters.pending_page.unwrap_or(1),
            )
            .await?,
            bank_reconciliation::statement_lines_page(
                ctx.firm.id,
                account_id,
                "conciliado",
                from,
                until,
                filters.reconciled_page.unwrap_or(1),
            )
            .await?,
            bank_reconciliation::statement_lines_page(
                ctx.firm.id,
                account_id,
                "ignorado",
                from,
                until,
                filters.ignored_page.unwrap_or(1),
            )
            .await?,
            Some(bank_reconciliation::summary(ctx.firm.id, account_id, from, until).await?),
        )
    } else {
        let empty = || bank_reconciliation::StatementLinePage {
            lines: Vec::new(),
            page: 1,
            last_page: 1,
        };
        (empty(), empty(), empty(), None)
    };
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let mut pending_lines = pending.lines;
    let mut reconciled_lines = reconciled.lines;
    let mut ignored_lines = ignored.lines;
    redact_reconciliation_lines(&user, ctx.firm.id, &mut pending_lines).await?;
    redact_reconciliation_lines(&user, ctx.firm.id, &mut reconciled_lines).await?;
    redact_reconciliation_lines(&user, ctx.firm.id, &mut ignored_lines).await?;
    Ok(inertia::render(
        "Erp/Finance/Reconciliation",
        props! {
            firm => ctx.firm,
            accounts => accounts,
            categories => categories,
            selected_account_id => selected_account_id,
            filters => json!({"from": from, "until": until}),
            pending_lines => pending_lines,
            reconciled_lines => reconciled_lines,
            ignored_lines => ignored_lines,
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

async fn import_statement(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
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
    let parsed = bank_reconciliation::parse_statement(&bytes)
        .map_err(|_| field_error("statement", "O arquivo não segue o layout OFX ou CSV esperado."))?;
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

async fn confirm_reconciliation(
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
}

async fn create_reconciliation_entry(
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
    bank_reconciliation::create_from_line(ctx.firm.id, id, input.category_id, ctx.membership.id, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/conciliacao?account_id={account_id}")))
}

#[laravel::input]
#[validate(authenticated)]
struct IgnoreLineInput {
    #[validate(required.message("Informe o motivo."), max_length(160).message("Use até 160 caracteres."))]
    reason: String,
}

async fn ignore_reconciliation_line(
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

async fn unignore_reconciliation_line(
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

async fn unmatch_reconciliation_line(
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

#[laravel::query]
struct BookFilters {
    from: String,
    until: String,
}

async fn show_book(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let filters = request.query::<BookFilters>().await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let recognition = db::query!("SELECT revenue_recognition FROM firms WHERE id={ctx.firm.id}")
        .scalar::<String>()
        .await?
        .unwrap_or_else(|| "caixa".to_owned());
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
            recognition => recognition,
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
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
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
    finance_books::audit_export(ctx.firm.id, "legacy_book", &filters.from, &filters.until, user.id).await?;
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "finance_book_csv", rows.len()).await?;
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
        "finance_titles" => !db::query!("SELECT id FROM finance_titles WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "bank_statement_imports" => {
            !db::query!("SELECT id FROM bank_statement_imports WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "bank_statement_lines" => {
            !db::query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "legal_cases" => !db::query!("SELECT id FROM legal_cases WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "economic_indices" => !db::query!("SELECT id FROM economic_indices WHERE firm_id = {firm_id} AND id = {id}")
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
