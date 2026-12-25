mod register;
mod store;

pub use register::register;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::config::app::App as AppConfig;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::config::public_address::firm_origin;
use crate::config::services::Whatsapp as WhatsappConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::jobs::ProcessWhatsappWebhook;
use crate::models::{FirmPolicy, User, WhatsappConnection, record_activity};
use crate::services::crm_funnel;
use crate::services::whatsapp::{WhatsappTransport, WhatsappTransportOverride, connection};

const ADM_WHATSAPP_PATH: &str = "/adm/whatsapp";

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct WhatsappConnectionInput {
    // Optional in the type so that an empty field is refused by the rules below, in Portuguese.
    waba_id: Option<String>,
    phone_number_id: Option<String>,
    display_phone_number: Option<String>,
    access_token: Option<String>,
    verify_token: Option<String>,
    expected_revision: Option<i64>,
}

impl ValidatesRequest for WhatsappConnectionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field(
                "waba_id",
                [
                    Rule::required().message("Informe o ID da conta comercial (WABA ID)."),
                    Rule::max_length(64).message("O WABA ID deve ter no máximo 64 caracteres."),
                ],
            )
            .field(
                "phone_number_id",
                [
                    Rule::required().message("Informe o ID do número de telefone (Phone Number ID)."),
                    Rule::max_length(64).message("O Phone Number ID deve ter no máximo 64 caracteres."),
                ],
            )
            .field(
                "display_phone_number",
                [Rule::max_length(32).message("O número de exibição deve ter no máximo 32 caracteres.")],
            ))
    }
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    whatsapp_config: Section<WhatsappConfig>,
    app: Section<AppConfig>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;

    let conn = find_connection(ctx.firm.id).await?;

    let configured_by_name = if let Some(uid) = conn.as_ref().and_then(|c| c.configured_by_user_id) {
        User::find(uid).await?.map(|u| u.name)
    } else {
        None
    };

    Ok(inertia::render(
        "Erp/Adm/Whatsapp",
        props! {
            firm => ctx.firm,
            connection => connection_props(conn, configured_by_name),
            provider_configured => whatsapp_config.is_meta_provider(),
            // One Meta app serves the whole installation (ADR 0057): the address is not the firm's domain.
            webhook_url => format!("{}/webhooks/whatsapp", firm_origin(&app, None)),
            app_secret_configured => whatsapp_config.app_secret.as_deref().is_some_and(|secret| !secret.is_empty()),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn find_connection(firm_id: i64) -> laravel::Result<Option<WhatsappConnection>> {
    WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await
}

fn connection_props(conn: Option<WhatsappConnection>, configured_by_name: Option<String>) -> Option<serde_json::Value> {
    conn.map(|c| {
        let (access_token, verify_token) = (c.read_access_token(), c.read_verify_token());
        // Nothing can be sent with a token that no key opens, whatever was true when it was saved (#519).
        let lost = access_token.is_err() && c.status != "disconnected";
        let (status, error_code) = match lost {
            true => ("error", Some("token_unreadable")),
            false => (c.status.as_str(), c.last_error_code.as_deref()),
        };
        json!({
            "id": c.id,
            "waba_id": c.waba_id,
            "phone_number_id": c.phone_number_id,
            "display_phone_number": c.display_phone_number,
            "status": status,
            "revision": c.revision,
            "configured_at": c.configured_at.map(|t| t.as_second()),
            "configured_by_name": configured_by_name,
            "last_webhook_at": c.last_webhook_at.map(|t| t.as_second()),
            "last_error_code": error_code,
            "number_verified_at": c.number_verified_at.map(|t| t.as_second()),
            "subscribed_at": c.subscribed_at.map(|t| t.as_second()),
            "checked_at": c.checked_at.map(|t| t.as_second()),
            "unreadable_message_at": c.unreadable_message_at.map(|t| t.as_second()),
            "verified_name": c.verified_name,
            "meta_display_phone": c.meta_display_phone,
            "app_name": c.app_name,
            "has_access_token": matches!(access_token, Ok(Some(_))),
            "has_verify_token": matches!(verify_token, Ok(Some(_))),
            "verify_token_unreadable": verify_token.is_err(),
        })
    })
}

/// Fields of the connection form that are normalised before saving.
struct ConnectionFields {
    waba_id: String,
    phone_number_id: String,
    display_phone: Option<String>,
}

impl ConnectionFields {
    fn from_form(form: &WhatsappConnectionInput) -> Self {
        Self {
            waba_id: form.waba_id.as_deref().unwrap_or_default().trim().to_string(),
            phone_number_id: form.phone_number_id.as_deref().unwrap_or_default().trim().to_string(),
            display_phone: form
                .display_phone_number
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        }
    }
}

/// Another firm holds the number. The message is generic: no cross-tenant oracle. Without Meta nobody can show that a
/// number is theirs, so there every saved row counts.
async fn ensure_phone_number_unclaimed(firm_id: i64, phone_number_id: &str, asks_meta: bool) -> laravel::Result<()> {
    let claimed = if asks_meta {
        connection::is_number_claimed(firm_id, phone_number_id).await?
    } else {
        WhatsappConnection::query()
            .filter(WhatsappConnection::phone_number_id.eq(phone_number_id) & WhatsappConnection::firm_id.ne(firm_id))
            .first()
            .await?
            .is_some()
    };
    if claimed {
        return Err(crm_funnel::field_error(
            "phone_number_id",
            "Não foi possível salvar a configuração deste Phone Number ID. Verifique os dados e tente novamente.",
        ));
    }
    Ok(())
}

async fn record_connection_activity(
    user: &User,
    firm_id: i64,
    action: &str,
    conn_id: i64,
    details: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user.id),
        action,
        Some("whatsapp_connection"),
        Some(conn_id),
        details,
    )
    .await?;
    Ok(())
}

/// The firm of the signed-in user, when it is the one of the path and the user may manage it.
async fn authorized_firm(user: &User, firm_id: i64) -> laravel::Result<()> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    if ctx.firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await
}

/// Asks Meta about the saved connection. Nothing is asked without `WHATSAPP_PROVIDER=meta`.
async fn check_with_meta(
    user: &User,
    firm_id: i64,
    config: &WhatsappConfig,
    transport: &dyn WhatsappTransport,
) -> laravel::Result<()> {
    if !config.is_meta_provider() {
        return Ok(());
    }
    let asks = |conn: &WhatsappConnection| conn.status != "disconnected" && conn.read_access_token().is_ok();
    let Some(conn) = find_connection(firm_id).await?.filter(asks) else {
        return Ok(());
    };
    if connection::check_connection(&conn, user.id, transport, &config.graph_base_url).await? {
        // Messages that arrived while the connection was not up are still queued.
        ProcessWhatsappWebhook { firm_id }.dispatch().await?;
    }
    Ok(())
}

pub async fn save(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_transport: Inject<WhatsappTransportOverride>,
    Valid(form): Valid<WhatsappConnectionInput>,
) -> laravel::Result<Redirect> {
    authorized_firm(&user, firm_id).await?;
    let fields = ConnectionFields::from_form(&form);
    let asks_meta = whatsapp_config.is_meta_provider();
    ensure_phone_number_unclaimed(firm_id, &fields.phone_number_id, asks_meta).await?;
    store::upsert_connection(store::Save {
        user: &user,
        firm_id,
        form: &form,
        fields,
        asks_meta,
    })
    .await?;

    let transport: &dyn WhatsappTransport = override_transport.0.as_deref().unwrap_or_else(|| &*whatsapp_transport);
    check_with_meta(&user, firm_id, &whatsapp_config, transport).await?;
    Ok(Redirect::to(ADM_WHATSAPP_PATH))
}

/// "Verificar de novo": the same questions to Meta about the data that are already saved.
pub async fn check(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_transport: Inject<WhatsappTransportOverride>,
) -> laravel::Result<Redirect> {
    authorized_firm(&user, firm_id).await?;
    let transport: &dyn WhatsappTransport = override_transport.0.as_deref().unwrap_or_else(|| &*whatsapp_transport);
    check_with_meta(&user, firm_id, &whatsapp_config, transport).await?;
    Ok(Redirect::to(ADM_WHATSAPP_PATH))
}

pub async fn disconnect(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
) -> laravel::Result<Redirect> {
    authorized_firm(&user, firm_id).await?;

    if let Some(mut conn) = find_connection(firm_id).await? {
        let conn_id = conn.id;
        let next_rev = conn.revision + 1;
        update!(conn {
            status: "disconnected".to_string(),
            access_token_encrypted: String::new(),
            revision: next_rev,
            configured_by_user_id: Some(user.id),
            configured_at: Some(laravel::now()),
            // The number is free again, and nothing of the old check describes a connection.
            number_verified_at: None,
            subscribed_at: None,
            checked_at: None,
            last_error_code: None,
        })
        .await?;

        record_activity(
            Some(firm_id),
            Some(user.id),
            "whatsapp.connection.disconnected",
            Some("whatsapp_connection"),
            Some(conn_id),
            json!({ "revision": next_rev }),
        )
        .await?;
    }

    Ok(Redirect::to(ADM_WHATSAPP_PATH))
}
