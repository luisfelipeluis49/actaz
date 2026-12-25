use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

use super::*;
use crate::http::handlers::adm::tax_settings;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::{crm_funnel::field_error, finance};

#[derive(Debug, Serialize, laravel::db::FromRow)]
struct FiscalProfile {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: String,
}

/// Hides the case behind an entry when the user may not see it (or it is gone); records a view otherwise.
async fn mask_entry_case(user: &User, firm_id: i64, entry: &mut finance::Entry) -> laravel::Result<()> {
    let Some(case_id) = entry.legal_case_id else {
        return Ok(());
    };
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        hide_entry_case(entry);
        return Ok(());
    }
    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?;
    let Some(legal_case) = legal_case else {
        hide_entry_case(entry);
        return Ok(());
    };
    if LegalCasePolicy::view(user, &legal_case).await {
        SealedCaseView::record(user.id, &legal_case, "finance_entry").await?;
        let text = legal_case.text();
        entry.case_reference = Some(text.case_number.unwrap_or(text.title));
    } else {
        hide_entry_case(entry);
    }
    Ok(())
}

fn hide_entry_case(entry: &mut finance::Entry) {
    entry.case_reference = Some("Processo restrito".to_owned());
    entry.description = "Processo restrito".to_owned();
    entry.reversal_reason = Some("Processo restrito".to_owned());
}

async fn fiscal_profile(firm_id: i64) -> laravel::Result<FiscalProfile> {
    db::query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm_id}")
        .select_as::<FiscalProfile>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FinancePolicy::view, firm_id).await?;
    let accounts = finance::accounts(firm_id).await?;
    let pix_keys = receiving::pix_keys_for(&user, firm_id).await?;
    let categories = finance::categories(firm_id).await?;
    let mut entries = finance::entries(firm_id).await?;
    for entry in &mut entries {
        mask_entry_case(&user, firm_id, entry).await?;
    }
    let fiscal = fiscal_profile(firm_id).await?;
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
            pix_keys => pix_keys,
            categories => categories,
            entries => entries,
            fiscal => fiscal,
            personal_expense_warning => personal_expense_warning,
            client_fund_overdue_count => client_fund_overdue_count,
            closed_months => finance::closed_months(firm_id).await?,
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

/// The number typed in a form; `None` when the field is empty.
pub(super) fn read_account_number(typed: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(typed) = typed.filter(|typed| !typed.trim().is_empty()) else {
        return Ok(None);
    };
    let message = "Informe a conta com números e, no fim, o dígito, que pode ser X. Exemplo: 12345-X.";
    let number = finance::parse_account_number(typed).ok_or_else(|| field_error("account_number", message))?;
    Ok(Some(number))
}

pub(super) async fn create_account(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: AccountInput = request.validate().await?;
    let opening_balance_cents = finance::parse_brl_cents(&input.opening_balance_brl);
    let account_number = read_account_number(input.account_number.as_deref())?;
    if !["banco", "caixa", "transitoria_terceiros"].contains(&input.kind.as_str())
        || opening_balance_cents.is_none()
        || !valid_date(&input.opened_on)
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
            account_number: account_number.as_deref(),
            opening_balance_cents: opening_balance_cents.expect("balance validated above"),
            opened_on: &input.opened_on,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn deactivate_account(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    finance::deactivate_account(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn reactivate_account(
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

pub(super) async fn create_category(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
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

pub(super) async fn update_category(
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
struct FiscalInput {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: Option<String>,
}

/// Validates the fiscal profile and returns the effective revenue-recognition method.
fn fiscal_recognition(input: &FiscalInput) -> laravel::Result<&str> {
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
    if !["caixa", "competencia"].contains(&revenue_recognition) {
        return Err(field_error(
            "revenue_recognition",
            "Selecione uma forma de reconhecimento válida.",
        ));
    }
    Ok(revenue_recognition)
}

pub(super) async fn update_fiscal_profile(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: FiscalInput = request.validate().await?;
    let revenue_recognition = fiscal_recognition(&input)?;
    let explicit_recognition_override = input.revenue_recognition.is_some() && input.legal_form != "autonomo_pf";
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
    Ok(Redirect::to(tax_settings::PATH).with("status", "Regime do escritório salvo."))
}
