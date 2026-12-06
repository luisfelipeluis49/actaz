use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmPolicy, User, WhatsappConnection, record_activity};
use crate::services::crm_funnel;
use crate::services::whatsapp::{WhatsappTransport, WhatsappTransportOverride, verify_phone_number_ownership};

const ADM_WHATSAPP_PATH: &str = "/adm/whatsapp";

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct WhatsappConnectionInput {
    waba_id: String,
    phone_number_id: String,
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
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;

    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(ctx.firm.id))
        .first()
        .await?;

    let configured_by_name = if let Some(uid) = conn.as_ref().and_then(|c| c.configured_by_user_id) {
        User::find(uid).await?.map(|u| u.name)
    } else {
        None
    };

    let connection_props = conn.map(|c| {
        json!({
            "id": c.id,
            "waba_id": c.waba_id,
            "phone_number_id": c.phone_number_id,
            "display_phone_number": c.display_phone_number,
            "status": c.status,
            "revision": c.revision,
            "configured_at": c.configured_at.map(|t| t.as_second()),
            "configured_by_name": configured_by_name,
            "last_webhook_at": c.last_webhook_at.map(|t| t.as_second()),
            "last_error_code": c.last_error_code,
            "has_access_token": !c.access_token_encrypted.as_str().is_empty(),
            "has_verify_token": !c.verify_token_encrypted.as_str().is_empty(),
        })
    });

    Ok(inertia::render(
        "Erp/Adm/Whatsapp",
        props! {
            firm => ctx.firm,
            connection => connection_props,
            provider_configured => whatsapp_config.is_meta_provider(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn save(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_transport: Inject<WhatsappTransportOverride>,
    Valid(form): Valid<WhatsappConnectionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    if ctx.firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;

    let waba_id = form.waba_id.trim().to_string();
    let phone_number_id = form.phone_number_id.trim().to_string();
    let display_phone = form
        .display_phone_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Ensure phone_number_id is not claimed by another firm (generic message: no cross-tenant oracle).
    if WhatsappConnection::query()
        .filter(WhatsappConnection::phone_number_id.eq(&phone_number_id) & WhatsappConnection::firm_id.ne(firm_id))
        .first()
        .await?
        .is_some()
    {
        return Err(crm_funnel::field_error(
            "phone_number_id",
            "Não foi possível salvar a configuração deste Phone Number ID. Verifique os dados e tente novamente.",
        ));
    }

    let transport: &dyn WhatsappTransport = override_transport.0.as_deref().unwrap_or_else(|| &*whatsapp_transport);

    let now = laravel::now();
    let existing = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?;

    if let Some(mut conn) = existing {
        let Some(expected) = form.expected_revision else {
            return Err(crm_funnel::field_error(
                "expected_revision",
                "Recarregue a página para obter a revisão atual antes de salvar.",
            ));
        };
        if conn.revision != expected {
            return Err(crm_funnel::field_error(
                "expected_revision",
                "As configurações foram atualizadas em outra aba. Recarregue a página e tente novamente.",
            ));
        }

        let access_token_plain = match form.access_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(tok) => tok.to_string(),
            None => {
                let stored = conn.access_token_encrypted.as_str().to_string();
                if stored.is_empty() {
                    return Err(crm_funnel::field_error(
                        "access_token",
                        "Informe o token de acesso do System User.",
                    ));
                }
                stored
            }
        };
        let verify_token_plain = match form.verify_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(tok) => tok.to_string(),
            None => conn.verify_token_encrypted.as_str().to_string(),
        };

        if verify_phone_number_ownership(
            transport,
            &whatsapp_config.graph_base_url,
            &phone_number_id,
            &access_token_plain,
        )
        .await
        .is_err()
        {
            return Err(crm_funnel::field_error(
                "phone_number_id",
                "Não foi possível validar a propriedade deste Phone Number ID com o token informado.",
            ));
        }

        let next_revision = conn.revision + 1;
        let conn_id = conn.id;
        update!(conn {
            waba_id: waba_id.clone(),
            phone_number_id: phone_number_id.clone(),
            display_phone_number: display_phone,
            access_token_encrypted: access_token_plain,
            verify_token_encrypted: verify_token_plain,
            status: "connected".to_string(),
            revision: next_revision,
            configured_by_user_id: Some(user.id),
            configured_at: Some(now),
            last_error_code: None,
        })
        .await?;

        record_activity(
            Some(firm_id),
            Some(user.id),
            "whatsapp.connection.updated",
            Some("whatsapp_connection"),
            Some(conn_id),
            json!({
                "waba_id": waba_id,
                "phone_number_id": phone_number_id,
                "revision": next_revision,
            }),
        )
        .await?;
    } else {
        let access_token = form
            .access_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| crm_funnel::field_error("access_token", "Informe o token de acesso do System User."))?;
        let verify_token = form
            .verify_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| crm_funnel::field_error("verify_token", "Informe o token de verificação do webhook."))?;

        if verify_phone_number_ownership(
            transport,
            &whatsapp_config.graph_base_url,
            &phone_number_id,
            access_token,
        )
        .await
        .is_err()
        {
            return Err(crm_funnel::field_error(
                "phone_number_id",
                "Não foi possível validar a propriedade deste Phone Number ID com o token informado.",
            ));
        }

        let conn = create!(WhatsappConnection {
            firm_id: firm_id,
            waba_id: waba_id.clone(),
            phone_number_id: phone_number_id.clone(),
            display_phone_number: display_phone,
            access_token_encrypted: access_token.to_string(),
            verify_token_encrypted: verify_token.to_string(),
            status: "connected".to_string(),
            revision: 1,
            configured_by_user_id: Some(user.id),
            configured_at: Some(now),
            last_webhook_at: None,
            last_error_code: None,
        })
        .await?;

        record_activity(
            Some(firm_id),
            Some(user.id),
            "whatsapp.connection.created",
            Some("whatsapp_connection"),
            Some(conn.id),
            json!({
                "waba_id": waba_id,
                "phone_number_id": phone_number_id,
                "revision": 1,
            }),
        )
        .await?;
    }

    Ok(Redirect::to(ADM_WHATSAPP_PATH))
}

pub async fn disconnect(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    if ctx.firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;

    if let Some(mut conn) = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?
    {
        let conn_id = conn.id;
        let next_rev = conn.revision + 1;
        update!(conn {
            status: "disconnected".to_string(),
            access_token_encrypted: String::new(),
            revision: next_rev,
            configured_by_user_id: Some(user.id),
            configured_at: Some(laravel::now()),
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
