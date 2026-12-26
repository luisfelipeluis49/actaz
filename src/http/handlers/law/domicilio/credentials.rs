//! The client company's API credentials (#81 J6): encrypted, one row per client, never shown again after they are
//! saved. Only set/replace (rotation), test and revoke exist. Revoking is a hard delete.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use super::log_admin;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::domicilio::{DomicilioClient, DomicilioCredential, DomicilioPolicy, DomicilioSecret};

#[laravel::input]
#[validate(authenticated)]
pub struct CredentialInput {
    #[validate(
        required.message("Informe o client_id gerado pela empresa."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub client_id: String,
    #[validate(
        required.message("Informe o client_secret gerado pela empresa."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub client_secret: String,
}

async fn save_secret(client: &DomicilioClient, user_id: i64, secret: DomicilioSecret) -> laravel::Result<&'static str> {
    let Some(mut credential) = DomicilioCredential::for_client(client.id).await? else {
        create!(DomicilioCredential {
            firm_id: client.firm_id,
            domicilio_client_id: client.id,
            secret: Some(secret),
            set_by_id: Some(user_id),
        })
        .await?;
        return Ok("credentials_set");
    };
    update!(credential {
        secret: Some(secret),
        tenant_id: None::<String>,
        tested_at: None::<laravel::time::Timestamp>,
        test_ok: None::<bool>,
        set_by_id: Some(user_id),
    })
    .await?;
    Ok("credentials_rotated")
}

/// Sets or replaces the credentials. Replacing forgets the tenant and the last test.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    if client.contract_ended_on.is_some() {
        return Err(super::field_error("client_id", "O contrato desta empresa terminou."));
    }
    let input = request.validate::<CredentialInput>().await?;
    let secret = DomicilioSecret {
        client_id: input.client_id.trim().to_string(),
        client_secret: input.client_secret.trim().to_string(),
    };

    let action = save_secret(&client, user.id, secret).await?;
    log_admin(&client, user.id, action, json!({})).await?;

    Ok(Redirect::back().with("status", "Credenciais salvas. Elas não serão exibidas novamente."))
}

/// Revokes: hard delete, and monitoring stops.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let deleted = hard_delete(&client).await?;
    log_admin(&client, user.id, "credentials_revoked", json!({ "deleted": deleted })).await?;

    Ok(Redirect::back().with(
        "status",
        "Credenciais revogadas e apagadas. O monitoramento foi desligado.",
    ))
}

/// Deletes the credentials and stops the monitoring; the number of credential rows deleted.
pub async fn hard_delete(client: &DomicilioClient) -> laravel::Result<u64> {
    let id = client.id;
    let firm_id = client.firm_id;
    let deleted =
        db::query!("DELETE FROM domicilio_credentials WHERE domicilio_client_id = {id} AND firm_id = {firm_id}")
            .delete()
            .await?;
    let mut client = client.clone();
    if client.monitoring_enabled {
        update!(client {
            monitoring_enabled: false,
            monitoring_changed_at: Some(laravel::now().timestamp()),
        })
        .await?;
    }
    Ok(deleted)
}
