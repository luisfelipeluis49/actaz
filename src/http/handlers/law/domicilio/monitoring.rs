//! Turning the listing on or off for one client company (#81 J2: off by default, only with the J1 checklist).

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use super::{field_error, log_admin};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::domicilio::{DomicilioClient, DomicilioCredential, DomicilioPolicy, DomicilioRepresentative};
use crate::services::domicilio::sync::auth_for;

#[laravel::input]
#[validate(authenticated)]
pub struct MonitoringInput {
    pub enabled: bool,
}

async fn ensure_ready(client: &DomicilioClient) -> laravel::Result<()> {
    if !client.checklist_complete() {
        return Err(field_error(
            "enabled",
            "Complete a autorização (os três itens do checklist) antes de ligar o monitoramento.",
        ));
    }
    let Some(credential) = DomicilioCredential::for_client(client.id).await? else {
        return Err(field_error(
            "enabled",
            "Cadastre as credenciais da API antes de ligar o monitoramento.",
        ));
    };
    let Some(representative) = DomicilioRepresentative::for_listing(client).await? else {
        return Err(field_error("enabled", "Cadastre ao menos um representante ativo."));
    };
    auth_for(client, &credential, &representative).map_err(|reason| field_error("enabled", reason))?;
    Ok(())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let mut client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let input = request.validate::<MonitoringInput>().await?;

    if input.enabled {
        ensure_ready(&client).await?;
    }
    if client.monitoring_enabled != input.enabled {
        update!(client {
            monitoring_enabled: input.enabled,
            monitoring_changed_at: Some(laravel::now().timestamp()),
        })
        .await?;
        log_admin(
            &client,
            user.id,
            "monitoring_changed",
            json!({ "enabled": input.enabled }),
        )
        .await?;
    }

    Ok(Redirect::back().with(
        "status",
        if input.enabled {
            "Monitoramento ligado."
        } else {
            "Monitoramento desligado."
        },
    ))
}
