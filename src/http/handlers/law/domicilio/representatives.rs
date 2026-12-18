//! The firm members a client company registered as its representatives in the Domicílio (#81 J1). The CPF goes in
//! the `On-behalf-Of` header; it is stored encrypted and shown only as `***.***.***-NN`.

use laravel::auth::Authenticated;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use super::{field_error, log_admin};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::domicilio::{DomicilioClient, DomicilioPolicy, DomicilioRepresentative};
use crate::models::{FirmUser, User};
use crate::support::br_documents::parse_cpf;

#[laravel::input]
#[validate(authenticated)]
pub struct RepresentativeInput {
    #[validate(required.message("Selecione o membro da equipe."))]
    pub user_id: i64,
    #[validate(required.message("Informe o CPF."), max_length(20).message("CPF inválido."))]
    pub cpf: String,
}

async fn validated_cpf(client: &DomicilioClient, firm_id: i64, input: &RepresentativeInput) -> laravel::Result<String> {
    if FirmUser::active_in_firm(input.user_id, firm_id).await?.is_none() {
        return Err(field_error("user_id", "Selecione um membro ativo do escritório."));
    }
    let Some(cpf) = parse_cpf(&input.cpf) else {
        return Err(field_error("cpf", "CPF inválido: confira os dígitos verificadores."));
    };
    if DomicilioRepresentative::for_user(client.id, input.user_id)
        .await?
        .is_some()
    {
        return Err(field_error("user_id", "Este membro já é representante desta empresa."));
    }
    Ok(cpf)
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let input = request.validate::<RepresentativeInput>().await?;

    let cpf = validated_cpf(&client, ctx.firm.id, &input).await?;

    let hint = cpf[cpf.len() - 2..].to_string();
    let representative = create!(DomicilioRepresentative {
        firm_id: ctx.firm.id,
        domicilio_client_id: client.id,
        user_id: input.user_id,
        cpf: cpf,
        cpf_hint: hint,
        created_by_id: Some(user.id),
    })
    .await?;
    log_admin(
        &client,
        user.id,
        "representative_added",
        json!({ "representative_id": representative.id, "user_id": input.user_id }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Representante cadastrado."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((id, representative_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let representative = DomicilioRepresentative::query()
        .filter(
            DomicilioRepresentative::id.eq(representative_id)
                & DomicilioRepresentative::domicilio_client_id.eq(client.id)
                & DomicilioRepresentative::firm_id.eq(ctx.firm.id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let removed_user = representative.user_id;
    representative.delete().await?;
    log_admin(
        &client,
        user.id,
        "representative_removed",
        json!({ "representative_id": representative_id, "user_id": removed_user }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Representante removido."))
}
