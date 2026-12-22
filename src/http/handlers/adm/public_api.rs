use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    FirmUser, OutboundWebhook, OutboundWebhookDelivery, OutboundWebhookPolicy, PersonalAccessToken,
    PersonalAccessTokenPolicy, User,
};
use crate::services::mcp;
use crate::services::public_api::{self, available_scopes_for_permissions};
use crate::services::webhooks_outbound::{self, AVAILABLE_EVENTS};

const ADM_API_PATH: &str = "/adm/api";

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct CreateTokenInput {
    name: String,
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
}

impl ValidatesRequest for CreateTokenInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "name",
            [
                Rule::required().message("Informe um nome para o token."),
                Rule::max_length(120).message("O nome do token deve ter no máximo 120 caracteres."),
            ],
        ))
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct CreateWebhookInput {
    name: String,
    url: String,
    events: Vec<String>,
}

impl ValidatesRequest for CreateWebhookInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field(
                "name",
                [
                    Rule::required().message("Informe um nome para o webhook."),
                    Rule::max_length(120).message("O nome do webhook deve ter no máximo 120 caracteres."),
                ],
            )
            .field(
                "url",
                [
                    Rule::required().message("Informe a URL HTTPS do webhook."),
                    Rule::max_length(2048).message("A URL do webhook é muito longa."),
                ],
            ))
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct UpdateWebhookInput {
    name: String,
    url: String,
    events: Vec<String>,
    active: bool,
}

impl ValidatesRequest for UpdateWebhookInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field(
                "name",
                [
                    Rule::required().message("Informe um nome para o webhook."),
                    Rule::max_length(120).message("O nome do webhook deve ter no máximo 120 caracteres."),
                ],
            )
            .field(
                "url",
                [
                    Rule::required().message("Informe a URL HTTPS do webhook."),
                    Rule::max_length(2048).message("A URL do webhook é muito longa."),
                ],
            ))
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct UpdateMcpInput {
    enabled: bool,
    acknowledged: Option<bool>,
}

impl ValidatesRequest for UpdateMcpInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

pub async fn index(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PersonalAccessTokenPolicy::view_any, ctx.firm.id).await?;

    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    let permissions = membership.permission_keys().await?;
    let can_manage_webhooks = OutboundWebhookPolicy::manage(&user, ctx.firm.id).await;

    let tokens = load_tokens(ctx.firm.id, user.id, can_manage_webhooks).await?;
    let (webhooks, recent_deliveries) = if can_manage_webhooks {
        load_webhooks_and_deliveries(ctx.firm.id).await?
    } else {
        (Vec::new(), Vec::new())
    };
    let mcp = mcp::firm_mcp_prop(&ctx.firm, can_manage_webhooks).await?;
    let revealed_token: Option<String> = session.pull("revealed_token");
    let revealed_webhook_secret: Option<String> = session.pull("revealed_webhook_secret");

    Ok(inertia::render(
        "Erp/Adm/PublicApi",
        props! {
            can_manage_webhooks => can_manage_webhooks,
            mcp => mcp,
            tokens => tokens,
            available_scopes => available_scopes_for_permissions(&permissions),
            webhooks => webhooks,
            available_events => AVAILABLE_EVENTS,
            recent_deliveries => recent_deliveries,
            revealed_token => revealed_token,
            revealed_webhook_secret => revealed_webhook_secret,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn update_mcp(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UpdateMcpInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    let updated =
        mcp::set_firm_mcp_enabled(ctx.firm.id, user.id, input.enabled, input.acknowledged.unwrap_or(false)).await?;
    let status = if updated.mcp_enabled {
        "Servidor MCP ativado com sucesso."
    } else {
        "Servidor MCP desativado com sucesso."
    };
    Ok(Redirect::to(ADM_API_PATH).with("status", status))
}

pub async fn store_token(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<CreateTokenInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PersonalAccessTokenPolicy::create, ctx.firm.id).await?;

    let issued =
        public_api::create_token(ctx.firm.id, user.id, &input.name, &input.scopes, input.expires_in_days).await?;
    session.flash("revealed_token", issued.plaintext);
    Ok(Redirect::to(ADM_API_PATH).with("status", "Token de acesso pessoal criado com sucesso."))
}

pub async fn rotate_token(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    session: Session,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let issued = public_api::rotate_token(ctx.firm.id, user.id, id).await?;
    session.flash("revealed_token", issued.plaintext);
    Ok(Redirect::to(ADM_API_PATH).with("status", "Token rotacionado com sucesso."))
}

pub async fn destroy_token(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    public_api::revoke_token(ctx.firm.id, user.id, id).await?;
    Ok(Redirect::to(ADM_API_PATH).with("status", "Token revogado com sucesso."))
}

pub async fn store_webhook(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<CreateWebhookInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    let (_webhook, secret) =
        webhooks_outbound::create_webhook(ctx.firm.id, user.id, &input.name, &input.url, &input.events).await?;
    session.flash("revealed_webhook_secret", secret);
    Ok(Redirect::to(ADM_API_PATH).with("status", "Webhook de saída criado com sucesso."))
}

pub async fn update_webhook(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateWebhookInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    webhooks_outbound::update_webhook(
        ctx.firm.id,
        user.id,
        id,
        &input.name,
        &input.url,
        &input.events,
        input.active,
    )
    .await?;
    Ok(Redirect::to(ADM_API_PATH).with("status", "Webhook atualizado com sucesso."))
}

pub async fn destroy_webhook(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    webhooks_outbound::delete_webhook(ctx.firm.id, user.id, id).await?;
    Ok(Redirect::to(ADM_API_PATH).with("status", "Webhook excluído com sucesso."))
}

pub async fn rotate_webhook_secret(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    session: Session,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    let (_webhook, secret) = webhooks_outbound::rotate_secret(ctx.firm.id, user.id, id).await?;
    session.flash("revealed_webhook_secret", secret);
    Ok(Redirect::to(ADM_API_PATH).with(
        "status",
        "Segredo de assinatura rotacionado (janela de transição de 24h ativa).",
    ))
}

pub async fn redeliver_webhook(
    Authenticated(user): Authenticated<User>,
    Params((id, delivery_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(OutboundWebhookPolicy::manage, ctx.firm.id).await?;

    webhooks_outbound::redeliver(ctx.firm.id, user.id, id, delivery_id).await?;
    Ok(Redirect::to(ADM_API_PATH).with("status", "Entrega reenfileirada para novo envio."))
}

async fn load_tokens(firm_id: i64, user_id: i64, is_admin: bool) -> laravel::Result<Vec<Value>> {
    let rows = if is_admin {
        PersonalAccessToken::query()
            .filter(PersonalAccessToken::firm_id.eq(firm_id))
            .order_by(PersonalAccessToken::id.desc())
            .limit(100)
            .get()
            .await?
    } else {
        PersonalAccessToken::query()
            .filter(PersonalAccessToken::firm_id.eq(firm_id) & PersonalAccessToken::user_id.eq(user_id))
            .order_by(PersonalAccessToken::id.desc())
            .limit(100)
            .get()
            .await?
    };

    Ok(rows
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "user_id": t.user_id,
                "name": t.name,
                "token_prefix": t.token_prefix,
                "scopes": t.scope_list(),
                "expires_at": t.expires_at.as_second(),
                "last_used_at": t.last_used_at.map(|ts| ts.as_second()),
                "revoked_at": t.revoked_at.map(|ts| ts.as_second()),
                "created_at": t.created_at.as_second(),
                "is_owner": t.user_id == user_id,
            })
        })
        .collect())
}

async fn load_webhooks_and_deliveries(firm_id: i64) -> laravel::Result<(Vec<Value>, Vec<Value>)> {
    Ok((load_webhooks(firm_id).await?, load_deliveries(firm_id).await?))
}

async fn load_webhooks(firm_id: i64) -> laravel::Result<Vec<Value>> {
    let webhooks = OutboundWebhook::query()
        .filter(OutboundWebhook::firm_id.eq(firm_id))
        .order_by(OutboundWebhook::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(webhooks
        .iter()
        .map(|w| {
            json!({
                "id": w.id,
                "name": w.name,
                "url": w.url,
                "events": w.event_list(),
                "active": w.active,
                "previous_secret_expires_at": w.previous_secret_expires_at.map(|ts| ts.as_second()),
                "created_at": w.created_at.as_second(),
                "updated_at": w.updated_at.as_second(),
            })
        })
        .collect())
}

async fn load_deliveries(firm_id: i64) -> laravel::Result<Vec<Value>> {
    let deliveries = OutboundWebhookDelivery::query()
        .filter(OutboundWebhookDelivery::firm_id.eq(firm_id))
        .order_by(OutboundWebhookDelivery::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(deliveries
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "webhook_id": d.webhook_id,
                "event_name": d.event_name,
                "delivery_id": d.delivery_id,
                "status": d.status,
                "attempts": d.attempts,
                "max_attempts": d.max_attempts,
                "next_attempt_at": d.next_attempt_at.as_second(),
                "last_http_status": d.last_http_status,
                "last_error": d.last_error,
                "delivered_at": d.delivered_at.map(|ts| ts.as_second()),
                "created_at": d.created_at.as_second(),
            })
        })
        .collect())
}
