use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::{self, FromRow};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::config::site::Site;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, LegalCase, SealedCaseView, User};
use crate::services::{finance, payments};

const PATH: &str = "/erp/financeiro/cobrancas";

#[derive(Serialize, FromRow)]
struct ConnectionView {
    id: i64,
    public_id: String,
    provider: String,
    environment: String,
    status: String,
    account_id: Option<i64>,
    configured_at: String,
    boleto_liberado: bool,
    boleto_confirmed_on: Option<String>,
    boleto_confirmation_reference: Option<String>,
}

#[derive(Serialize)]
struct ChargeableTitle {
    id: i64,
    due_on: String,
    outstanding_cents: String,
    status: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
}

#[derive(Serialize, FromRow)]
struct InboxError {
    id: i64,
    kind: String,
    error_code: Option<String>,
    attempts: i16,
    received_at: String,
}

#[laravel::query]
pub struct ChargeFilters {
    pub title_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct ConnectionInput {
    #[validate(required)]
    provider: String,
    #[validate(required)]
    environment: String,
    #[validate(required)]
    api_key: String,
    #[validate(min_value(1))]
    settlement_account_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
struct RawAccountInput {
    settlement_account_id: Option<serde_json::Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct BoletoConfirmationInput {
    provider_confirmed: bool,
    #[validate(required)]
    provider_on: Date,
    #[validate(required, max_length(120))]
    provider_reference: String,
    settings_verified: bool,
    #[validate(required)]
    settings_on: Date,
    #[validate(required, max_length(120))]
    settings_reference: String,
    dashboard_verified: bool,
    #[validate(required)]
    dashboard_on: Date,
    #[validate(required, max_length(120))]
    dashboard_reference: String,
    serasa_verified: bool,
    #[validate(required)]
    serasa_on: Date,
    #[validate(required, max_length(120))]
    serasa_reference: String,
}

#[laravel::input]
#[validate(authenticated)]
struct ChargeInput {
    #[validate(required)]
    kind: String,
    amount_brl: Option<String>,
    #[validate(required)]
    due_on: Date,
}

#[laravel::input]
#[validate(authenticated)]
struct RawChargeInput {
    kind: Option<String>,
    amount_brl: Option<String>,
    due_on: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct RawPayerDocumentInput {
    document_kind: Option<String>,
    document: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct RawApiKeyInput {
    api_key: Option<String>,
}

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/cobrancas/conexao", connect);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/validacao", validate_connection);
    route.put("/erp/financeiro/cobrancas/conexao/{id}/credenciais", rotate_credentials);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/token", regenerate_webhook_token);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/desconexao", disconnect);
    route.put("/erp/financeiro/cobrancas/conexao/{id}/conta", update_account);
    route.post("/erp/financeiro/cobrancas/liberacao-boleto", record_boleto_confirmation);
    route.get("/erp/financeiro/cobrancas/segredo/{id}", show_secret_reveal);
    route.post(
        "/erp/financeiro/cobrancas/documentos/{contact_id}",
        store_payer_document,
    );
    route.post("/erp/financeiro/titulos/{title_id}/cobrancas", create_charge);
    route.post("/erp/financeiro/cobrancas/{id}/cancelamento", cancel_charge);
}

async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ChargeFilters>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let administrator = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let receivables = finance::titles(ctx.firm.id, "receber").await?;
    let mut titles = Vec::new();
    for title in receivables
        .into_iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"))
    {
        if let Some(case_id) = title.legal_case_id
            && !case_visible(&user, ctx.firm.id, case_id, "finance_title").await?
        {
            continue;
        }
        titles.push(ChargeableTitle {
            id: title.id,
            due_on: title.due_on,
            outstanding_cents: title.outstanding_cents,
            status: title.status,
            contact_id: title.contact_id,
            contact_name: title.contact_name,
        });
    }
    let connection = db::query!("SELECT p.id,p.public_id::text AS public_id,p.provider,p.environment,p.status,p.settlement_account_id AS account_id,p.credentials_updated_at::text AS configured_at,f.boleto_liberado,f.boleto_confirmed_on::text AS boleto_confirmed_on,f.boleto_confirmation_reference FROM payment_provider_connections p JOIN firms f ON f.id=p.firm_id WHERE p.firm_id={ctx.firm.id} ORDER BY p.id DESC LIMIT 1")
        .select_one_as::<ConnectionView>().await?;
    let inbox_errors = if administrator {
        db::query!("SELECT id,'webhook'::text AS kind,last_error_code AS error_code,attempts,received_at::text AS received_at FROM payment_webhook_inbox WHERE firm_id={ctx.firm.id} AND status='erro'
            UNION ALL
            SELECT id,'cancelamento'::text AS kind,cancellation_error_code AS error_code,cancellation_attempts AS attempts,created_at::text AS received_at FROM finance_charges WHERE firm_id={ctx.firm.id} AND status='erro' AND cancellation_attempts>=8
            ORDER BY received_at DESC,id DESC LIMIT 100")
            .select_as::<InboxError>().await?
    } else {
        Vec::new()
    };
    let mut charges = Vec::new();
    for charge in payments::charges(ctx.firm.id).await? {
        if let Some(case_id) = charge.legal_case_id
            && !case_visible(&user, ctx.firm.id, case_id, "finance_charge").await?
        {
            continue;
        }
        charges.push(charge);
    }
    let webhook_url = connection.as_ref().map(|connection| {
        format!(
            "{}/webhooks/pagamentos/asaas/{}",
            request.origin(),
            connection.public_id
        )
    });
    Ok(inertia::render(
        "Erp/Finance/Charges",
        props! {
            firm => ctx.firm,
            administrator => administrator,
            connection => connection,
            webhook_url => webhook_url,
            accounts => accounts,
            titles => titles,
            selected_title_id => filters.title_id,
            charges => charges,
            inbox_errors => inbox_errors,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn connect(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<ConnectionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let (input, request) = input.into_parts();
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (_connection_id, reveal_id) = payments::create_connection(
        ctx.firm.id,
        &input.provider,
        &input.environment,
        payments::Credentials {
            api_key: input.api_key,
            environment: input.environment.clone(),
        },
        input.settlement_account_id,
        membership.id,
        user.id,
    )
    .await?;
    let _ = request;
    Ok(Redirect::to(format!("{PATH}/segredo/{reveal_id}")))
}

async fn validate_connection(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<Site>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_connection(ctx.firm.id, id).await?;
    let valid = if config.uses_fake_payment_provider() {
        payments::validate_connection(ctx.firm.id, id, payments::configured_test_provider()).await?
    } else {
        payments::validate_connection(ctx.firm.id, id, &payments::AsaasProvider).await?
    };
    if valid {
        inertia::flash("toast", "Conexão validada com o Asaas.")?;
    } else {
        return Err(field_error(
            "connection",
            "Não foi possível validar as credenciais do provedor.",
        ));
    }
    Ok(Redirect::to(PATH))
}

async fn rotate_credentials(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<Site>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_connection(ctx.firm.id, id).await?;
    let input: RawApiKeyInput = request.parse()?;
    let api_key = input
        .api_key
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| field_error("api_key", "Informe a chave do Asaas."))?;
    let environment =
        db::query!("SELECT environment FROM payment_provider_connections WHERE firm_id={ctx.firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    let credentials = payments::Credentials {
        api_key,
        environment: environment.clone(),
    };
    let valid = if config.uses_fake_payment_provider() {
        payments::PaymentProvider::validate(payments::configured_test_provider(), &credentials, &environment).await?
    } else {
        payments::PaymentProvider::validate(&payments::AsaasProvider, &credentials, &environment).await?
    };
    if !valid {
        return Err(field_error(
            "api_key",
            "Não foi possível validar a nova chave do Asaas.",
        ));
    }
    let identity = if config.uses_fake_payment_provider() {
        payments::PaymentProvider::account_identity(payments::configured_test_provider(), &credentials).await?
    } else {
        payments::PaymentProvider::account_identity(&payments::AsaasProvider, &credentials).await?
    };
    let reveal_id = payments::rotate_connection_credentials(ctx.firm.id, id, credentials, &identity, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/segredo/{reveal_id}")))
}

async fn regenerate_webhook_token(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let reveal_id = payments::regenerate_webhook_token(ctx.firm.id, id, user.id).await?;
    let _ = request;
    Ok(Redirect::to(format!("{PATH}/segredo/{reveal_id}")))
}

async fn disconnect(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    payments::disconnect_connection(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn update_account(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_connection(ctx.firm.id, id).await?;
    let input: RawAccountInput = request.parse()?;
    let value = input.settlement_account_id.and_then(|value| match value {
        serde_json::Value::String(value) => Some(value),
        serde_json::Value::Number(value) => Some(value.to_string()),
        _ => None,
    });
    let account_id = value
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| field_error("settlement_account_id", "Selecione uma conta bancária válida."))?;
    payments::ensure_settlement_account_exists(ctx.firm.id, account_id).await?;
    payments::update_settlement_account(ctx.firm.id, id, account_id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn record_boleto_confirmation(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<BoletoConfirmationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let (input, _) = input.into_parts();
    payments::record_boleto_attestations(
        ctx.firm.id,
        payments::BoletoAttestations {
            provider_confirmed: input.provider_confirmed,
            provider_on: &input.provider_on.to_string(),
            provider_reference: &input.provider_reference,
            settings_verified: input.settings_verified,
            settings_on: &input.settings_on.to_string(),
            settings_reference: &input.settings_reference,
            dashboard_verified: input.dashboard_verified,
            dashboard_on: &input.dashboard_on.to_string(),
            dashboard_reference: &input.dashboard_reference,
            serasa_verified: input.serasa_verified,
            serasa_on: &input.serasa_on.to_string(),
            serasa_reference: &input.serasa_reference,
        },
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn store_payer_document(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let input: RawPayerDocumentInput = request.parse()?;
    let document_kind = input
        .document_kind
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| field_error("document_kind", "Informe o tipo de documento."))?;
    let document = input
        .document
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| field_error("document", "Informe o CPF ou CNPJ."))?;
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    payments::save_payer_document(
        ctx.firm.id,
        contact_id,
        &document_kind,
        &document,
        membership.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn create_charge(
    Authenticated(user): Authenticated<User>,
    Params(title_id): Params<i64>,
    config: Section<Site>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", title_id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, title_id).await?;
    let input: RawChargeInput = request.parse()?;
    let kind = input
        .kind
        .as_deref()
        .filter(|value| matches!(*value, "boleto" | "pix"))
        .ok_or_else(|| field_error("kind", "Selecione boleto ou PIX."))?;
    let amount_cents = match input.amount_brl.as_deref().filter(|value| !value.trim().is_empty()) {
        Some(value) => Some(
            finance::parse_brl_cents(value)
                .ok_or_else(|| field_error("amount_brl", "Informe um valor em reais válido."))?,
        ),
        None => None,
    };
    let due_on = input
        .due_on
        .as_deref()
        .and_then(|value| value.parse::<Date>().ok())
        .ok_or_else(|| field_error("due_on", "Informe uma data válida."))?
        .to_string();
    if config.uses_fake_payment_provider() {
        payments::create_charge(
            ctx.firm.id,
            title_id,
            kind,
            amount_cents,
            &due_on,
            payments::configured_test_provider(),
            user.id,
        )
        .await?;
    } else {
        payments::create_charge(
            ctx.firm.id,
            title_id,
            kind,
            amount_cents,
            &due_on,
            &payments::AsaasProvider,
            user.id,
        )
        .await?;
    }
    Ok(Redirect::to(PATH))
}

async fn cancel_charge(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<Site>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let title_id = db::query!("SELECT title_id FROM finance_charges WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ensure_title_case_visible(&user, ctx.firm.id, title_id).await?;
    if config.uses_fake_payment_provider() {
        payments::cancel_charge(ctx.firm.id, id, payments::configured_test_provider(), user.id).await?;
    } else {
        payments::cancel_charge(ctx.firm.id, id, &payments::AsaasProvider, user.id).await?;
    }
    Ok(Redirect::to(PATH))
}

async fn show_secret_reveal(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let (token, public_id) = payments::consume_secret_reveal(ctx.firm.id, user.id, &id).await?;
    Ok(inertia::render(
        "Erp/Finance/WebhookToken",
        props! {
            firm => ctx.firm,
            token => token,
            webhook_url => format!("{}/webhooks/pagamentos/asaas/{public_id}", request.origin()),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn ensure_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<()> {
    let exists = match table {
        "finance_titles" => !db::query!("SELECT id FROM finance_titles WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        _ => false,
    };
    if exists { Ok(()) } else { Err(laravel::abort(404)) }
}

async fn ensure_title_case_visible(user: &User, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let case_id =
        db::query!("SELECT legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = case_id
        && !case_visible(user, firm_id, case_id, "finance_charge").await?
    {
        return Err(laravel::abort(404));
    }
    Ok(())
}

async fn case_visible(user: &User, firm_id: i64, case_id: i64, surface: &'static str) -> laravel::Result<bool> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok(false);
    }
    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?;
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, surface).await?;
        Ok(true)
    } else {
        Ok(false)
    }
}

async fn ensure_connection(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM payment_provider_connections WHERE firm_id={firm_id} AND id={id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
