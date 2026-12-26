//! "Testar conexão": `GET /api/v1/eu` with the stored credentials and a representative's CPF. Records the result and
//! the tenant id; never returns the credentials.

use laravel::auth::Authenticated;
use laravel::container::Inject;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use super::log_admin;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::domicilio::{DomicilioClient, DomicilioCredential, DomicilioPolicy, DomicilioRepresentative};
use crate::services::domicilio::DomicilioApi;
use crate::services::domicilio::sync::auth_for;

async fn testing_representative(client: &DomicilioClient, user_id: i64) -> laravel::Result<DomicilioRepresentative> {
    let representative = match DomicilioRepresentative::for_user(client.id, user_id).await? {
        Some(r) => Some(r),
        None => DomicilioRepresentative::for_listing(client).await?,
    };
    representative
        .ok_or_else(|| super::field_error("connection", "Cadastre ao menos um representante antes de testar."))
}

fn connection_failed(reason: &str) -> laravel::Error {
    super::field_error("connection", &format!("Falha na conexão: {reason}"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    api: Inject<dyn DomicilioApi>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let mut credential = DomicilioCredential::for_client(client.id)
        .await?
        .ok_or_else(|| super::field_error("connection", "Cadastre as credenciais antes de testar."))?;
    let representative = testing_representative(&client, user.id).await?;

    let mut auth =
        auth_for(&client, &credential, &representative).map_err(|reason| super::field_error("connection", reason))?;
    auth.tenant_id = None;
    let result = api.whoami(&auth).await;
    let ok = result.is_ok();
    let tenant = result.as_ref().ok().cloned().or(credential.tenant_id.clone());
    update!(credential {
        tested_at: Some(laravel::now().timestamp()),
        test_ok: Some(ok),
        tenant_id: tenant,
    })
    .await?;
    log_admin(
        &client,
        user.id,
        "connection_tested",
        json!({ "ok": ok, "http_status": result.as_ref().err().and_then(|e| e.http_status) }),
    )
    .await?;

    match result {
        Ok(_) => Ok(Redirect::back().with("status", "Conexão com o Domicílio funcionando.")),
        Err(error) => Err(connection_failed(&error.message_pt())),
    }
}
