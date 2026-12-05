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
use crate::models::{FinancePolicy, FirmUser, User};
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
struct AccountInput {
    #[validate(min_value(1))]
    settlement_account_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
struct BoletoConfirmationInput {
    #[serde(default)]
    confirmed: bool,
    #[validate(required)]
    confirmed_on: Date,
    #[validate(required, max_length(120))]
    document_reference: String,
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
struct PayerDocumentInput {
    #[validate(required)]
    document_kind: String,
    #[validate(required)]
    document: String,
}

#[laravel::input]
#[validate(authenticated)]
struct ApiKeyInput {
    #[validate(required)]
    api_key: String,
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
    let titles: Vec<ChargeableTitle> = receivables
        .into_iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"))
        .map(|title| ChargeableTitle {
            id: title.id,
            due_on: title.due_on,
            outstanding_cents: title.outstanding_cents,
            status: title.status,
            contact_id: title.contact_id,
            contact_name: title.contact_name,
        })
        .collect();
    let connection = db::query!("SELECT p.id,p.public_id::text AS public_id,p.provider,p.environment,p.status,p.settlement_account_id AS account_id,p.credentials_updated_at::text AS configured_at,f.boleto_liberado,f.boleto_confirmed_on::text AS boleto_confirmed_on,f.boleto_confirmation_reference FROM payment_provider_connections p JOIN firms f ON f.id=p.firm_id WHERE p.firm_id={ctx.firm.id} ORDER BY p.id DESC LIMIT 1")
        .select_one_as::<ConnectionView>().await?;
    let inbox_errors = if administrator {
        db::query!("SELECT id,last_error_code AS error_code,attempts,received_at::text AS received_at FROM payment_webhook_inbox WHERE firm_id={ctx.firm.id} AND status='erro' ORDER BY received_at DESC,id DESC LIMIT 100")
            .select_as::<InboxError>().await?
    } else {
        Vec::new()
    };
    let charges = payments::charges(ctx.firm.id).await?;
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
    let (connection_id, token) = payments::create_connection(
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
    let public_id = db::query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={ctx.firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    let webhook_url = format!("{}/webhooks/pagamentos/asaas/{public_id}", request.origin());
    inertia::flash("webhook_token", token)?;
    inertia::flash("webhook_url", webhook_url)?;
    Ok(Redirect::to(PATH))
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
        payments::validate_connection(ctx.firm.id, payments::configured_test_provider()).await?
    } else {
        payments::validate_connection(ctx.firm.id, &payments::AsaasProvider).await?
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
    input: ValidRequest<ApiKeyInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_connection(ctx.firm.id, id).await?;
    let (input, request) = input.into_parts();
    let environment =
        db::query!("SELECT environment FROM payment_provider_connections WHERE firm_id={ctx.firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    let credentials = payments::Credentials {
        api_key: input.api_key,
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
    let token = payments::rotate_connection_credentials(ctx.firm.id, id, credentials, user.id).await?;
    let connection =
        db::query!("SELECT public_id::text FROM payment_provider_connections WHERE firm_id={ctx.firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    inertia::flash("webhook_token", token)?;
    inertia::flash(
        "webhook_url",
        format!("{}/webhooks/pagamentos/asaas/{connection}", request.origin()),
    )?;
    Ok(Redirect::to(PATH))
}

async fn regenerate_webhook_token(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let token = payments::regenerate_webhook_token(ctx.firm.id, id, user.id).await?;
    let public_id =
        db::query!("SELECT public_id::text FROM payment_provider_connections WHERE firm_id={ctx.firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    inertia::flash("webhook_token", token)?;
    inertia::flash(
        "webhook_url",
        format!("{}/webhooks/pagamentos/asaas/{public_id}", request.origin()),
    )?;
    Ok(Redirect::to(PATH))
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
    Valid(input): Valid<AccountInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    payments::update_settlement_account(ctx.firm.id, id, input.settlement_account_id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn record_boleto_confirmation(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<BoletoConfirmationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    if !input.confirmed {
        return Err(field_error(
            "confirmed",
            "Confirme que o provedor enviou a confirmação por escrito.",
        ));
    }
    let confirmed_on = input.confirmed_on.to_string();
    payments::record_boleto_confirmation(ctx.firm.id, &confirmed_on, &input.document_reference, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn store_payer_document(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    Valid(input): Valid<PayerDocumentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    payments::save_payer_document(
        ctx.firm.id,
        contact_id,
        &input.document_kind,
        &input.document,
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
    Valid(input): Valid<ChargeInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let amount_cents = match input.amount_brl.as_deref().filter(|value| !value.trim().is_empty()) {
        Some(value) => Some(
            finance::parse_brl_cents(value)
                .ok_or_else(|| field_error("amount_brl", "Informe um valor em reais válido."))?,
        ),
        None => None,
    };
    let due_on = input.due_on.to_string();
    if config.uses_fake_payment_provider() {
        payments::create_charge(
            ctx.firm.id,
            title_id,
            &input.kind,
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
            &input.kind,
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
    if config.uses_fake_payment_provider() {
        payments::cancel_charge(ctx.firm.id, id, payments::configured_test_provider(), user.id).await?;
    } else {
        payments::cancel_charge(ctx.firm.id, id, &payments::AsaasProvider, user.id).await?;
    }
    Ok(Redirect::to(PATH))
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
