use crate::config::site::Site;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::payments;
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use super::{PATH, ensure_connection, field_error, webhook_url};

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ConnectionInput {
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
struct RawApiKeyInput {
    api_key: Option<String>,
}

pub(super) async fn connect(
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

pub(super) async fn validate_connection(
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

/// Asks the provider whether the new key works in the connection's environment.
async fn ensure_key_is_valid(
    config: &Section<Site>,
    credentials: &payments::Credentials,
    environment: &str,
) -> laravel::Result<()> {
    let valid = if config.uses_fake_payment_provider() {
        payments::PaymentProvider::validate(payments::configured_test_provider(), credentials, environment).await?
    } else {
        payments::PaymentProvider::validate(&payments::AsaasProvider, credentials, environment).await?
    };
    if !valid {
        return Err(field_error(
            "api_key",
            "Não foi possível validar a nova chave do Asaas.",
        ));
    }
    Ok(())
}

pub(super) async fn rotate_credentials(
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
    ensure_key_is_valid(&config, &credentials, &environment).await?;
    let identity = if config.uses_fake_payment_provider() {
        payments::PaymentProvider::account_identity(payments::configured_test_provider(), &credentials).await?
    } else {
        payments::PaymentProvider::account_identity(&payments::AsaasProvider, &credentials).await?
    };
    let reveal_id = payments::rotate_connection_credentials(ctx.firm.id, id, credentials, &identity, user.id).await?;
    Ok(Redirect::to(format!("{PATH}/segredo/{reveal_id}")))
}

pub(super) async fn regenerate_webhook_token(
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

pub(super) async fn disconnect(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    payments::disconnect_connection(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn update_account(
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

pub(super) async fn show_secret_reveal(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let (token, public_id) = payments::consume_secret_reveal(ctx.firm.id, user.id, &id).await?;
    let webhook_url = webhook_url(&request, &ctx.firm, &public_id);
    Ok(inertia::render(
        "Erp/Finance/WebhookToken",
        props! {
            firm => ctx.firm,
            token => token,
            webhook_url => webhook_url,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
