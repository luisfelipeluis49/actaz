use std::collections::HashSet;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::finance::FinanceTitle;
use crate::services::sod::{self, SodRule};
use crate::services::{crm_funnel::field_error, finance, finance_collection};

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

pub(super) async fn title_index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let (kind, filters) = title_filters(&request, ctx.firm.id).await?;
    let kind = kind.as_str();
    let (titles, case_label) = filtered_titles(&user, ctx.firm.id, kind, &filters).await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let categories = finance::categories(ctx.firm.id).await?;
    let settlements = listed_settlements(ctx.firm.id, kind, &titles, filters.legal_case_id.is_some()).await?;
    let charge_settings = finance_collection::charge_settings(ctx.firm.id).await?;
    let reminders = visible_reminders(ctx.firm.id, &titles).await?;
    let charge_previews = title_charge_previews(&ctx, kind, &titles).await?;
    let preview_date = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let (open_total, overdue_total, paid_total) = title_totals(&titles, &settlements)?;
    let collection_reminders_auto_send = ctx.firm.collection_reminders_auto_send;
    Ok(inertia::render(
        "Erp/Finance/Titles",
        props! {
            firm => ctx.firm,
            kind => kind,
            filters => filters,
            case_label => case_label,
            accounts => accounts,
            categories => categories,
            titles => titles,
            settlements => settlements,
            charge_settings => charge_settings,
            reminders => reminders,
            collection_reminders_auto_send => collection_reminders_auto_send,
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

/// Payments of the kind's titles. With a case filter, only the listed titles' are sent: the rest would tell
/// what a title left out of the list was paid.
async fn listed_settlements(
    firm_id: i64,
    kind: &str,
    titles: &[FinanceTitle],
    listed_only: bool,
) -> laravel::Result<Vec<finance::TitleSettlement>> {
    let mut settlements = finance::title_settlements(firm_id, kind).await?;
    if listed_only {
        let listed: HashSet<i64> = titles.iter().map(|title| title.id).collect();
        settlements.retain(|row| listed.contains(&row.title_id));
    }
    Ok(settlements)
}

/// Excludes reminders belonging to titles masked as restricted sealed cases.
async fn visible_reminders(
    firm_id: i64,
    titles: &[finance::FinanceTitle],
) -> laravel::Result<Vec<finance_collection::ReminderRow>> {
    let mut reminders = finance_collection::reminders_for_titles(firm_id).await?;
    reminders.retain(|reminder| {
        titles
            .iter()
            .any(|t| t.id == reminder.title_id && t.case_reference.as_deref() != Some("Processo restrito"))
    });
    Ok(reminders)
}

/// Charge previews are only computed for receivables.
async fn title_charge_previews(
    ctx: &FirmContext,
    kind: &str,
    titles: &[finance::FinanceTitle],
) -> laravel::Result<Vec<finance_collection::ChargePreview>> {
    if kind != "receber" {
        return Ok(Vec::new());
    }
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    finance_collection::charge_previews(ctx.firm.id, titles, today).await
}

/// Open, overdue and paid-this-period totals in cents, as strings.
fn title_totals(
    titles: &[finance::FinanceTitle],
    settlements: &[finance::TitleSettlement],
) -> laravel::Result<(String, String, String)> {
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
    Ok((open_total, overdue_total, paid_total))
}

pub(super) async fn export_titles(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let (kind, filters) = title_filters(&request, ctx.firm.id).await?;
    let (titles, _) = filtered_titles(&user, ctx.firm.id, &kind, &filters).await?;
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

pub(super) async fn create_title(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: TitleTargets = request.parse()?;
    ensure_title_targets(&user, &ctx, &targets).await?;
    let input: TitleInput = request.parse()?;
    let amount = check_title_input(&input)?;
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

/// Checks the optional ids of a new title; a linked case must be visible to the user.
async fn ensure_title_targets(user: &User, ctx: &FirmContext, targets: &TitleTargets) -> laravel::Result<()> {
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
    Ok(())
}

/// Validates the new title's fields and returns the parsed total in cents.
fn check_title_input(input: &TitleInput) -> laravel::Result<Option<i64>> {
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
    Ok(amount)
}

/// Separation of duties: the user settling or cancelling a title must not be its creator.
async fn enforce_title_sod(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<()> {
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
    .await
}

/// Parses the settlement amounts; principal must be positive, the rest non-negative.
fn parse_settlement_amounts(input: &TitleSettlementInput) -> laravel::Result<(i64, i64, i64)> {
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
    Ok((principal.unwrap(), extra.unwrap(), discount.unwrap()))
}

pub(super) async fn settle_title(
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
    enforce_title_sod(&user, &ctx, id).await?;
    let (principal, extra, discount) = parse_settlement_amounts(&input)?;
    let member_id = finance_member_id(ctx.firm.id, user.id).await?;
    finance::settle_title(
        ctx.firm.id,
        id,
        finance::NewSettlement {
            account_id: input.account_id,
            principal_cents: principal,
            acrescimo_cents: extra,
            desconto_cents: discount,
            paid_on: &input.paid_on,
            created_by: member_id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("/erp/financeiro/titulos?kind={kind}")))
}

pub(super) async fn undo_title_settlement(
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

pub(super) async fn cancel_title(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, id).await?;
    let kind = finance_title_kind(ctx.firm.id, id).await?;
    enforce_title_sod(&user, &ctx, id).await?;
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

/// Hides what a title says of a case the user may not open.
pub(super) async fn mask_titles(user: &User, firm_id: i64, titles: &mut [FinanceTitle]) -> laravel::Result<()> {
    for title in titles {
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
    Ok(())
}

pub(super) async fn ensure_title_case_visible(user: &User, firm_id: i64, title_id: i64) -> laravel::Result<()> {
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
