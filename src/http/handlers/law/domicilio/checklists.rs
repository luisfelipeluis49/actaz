//! The J1 checklist of a client company (#81 J1). All three items are required before monitoring can be turned on
//! or a communication opened; each is recorded with its date, reference and who recorded it. Clearing an item turns
//! monitoring off.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::json;

use super::{field_error, log_admin};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::domicilio::{DomicilioClient, DomicilioPolicy};

#[laravel::input]
#[validate(authenticated)]
pub struct ChecklistInput {
    /// `representation`, `authorization` or `dpa`.
    #[validate(required, one_of("representation", "authorization", "dpa").message("Item inválido."))]
    pub item: String,
    /// Empty clears the item.
    #[validate(date.message("Informe uma data válida."))]
    pub on: Option<civil::Date>,
    #[validate(max_length(500).message("Use no máximo :max caracteres."))]
    pub reference: Option<String>,
    /// Who signed the authorization term or power of attorney (item 2).
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub signed_by: Option<String>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let mut client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let input = request.validate::<ChecklistInput>().await?;

    let reference = input.reference.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    let signed_by = input.signed_by.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    if let Some(on) = input.on {
        if on > today {
            return Err(field_error("on", "A data não pode estar no futuro."));
        }
        if reference.is_none() {
            return Err(field_error("reference", "Informe a referência do documento."));
        }
        if input.item == "authorization" && signed_by.is_none() {
            return Err(field_error(
                "signed_by",
                "Informe quem assinou a autorização ou procuração.",
            ));
        }
    }
    let recorded_by = input.on.map(|_| user.id);
    let reference = input.on.and(reference);

    match input.item.as_str() {
        "representation" => {
            update!(client {
                representation_confirmed_on: input.on,
                representation_reference: reference,
                representation_recorded_by_id: recorded_by,
            })
            .await?
        }
        "authorization" => {
            update!(client {
                authorization_signed_on: input.on,
                authorization_signed_by: input.on.and(signed_by),
                authorization_reference: reference,
                authorization_recorded_by_id: recorded_by,
            })
            .await?
        }
        _ => {
            update!(client {
                dpa_signed_on: input.on,
                dpa_reference: reference,
                dpa_recorded_by_id: recorded_by,
            })
            .await?
        }
    }

    let mut message = "Checklist atualizado.";
    if client.monitoring_enabled && !client.checklist_complete() {
        update!(client {
            monitoring_enabled: false,
            monitoring_changed_at: Some(laravel::now().timestamp()),
        })
        .await?;
        message = "Checklist atualizado. O monitoramento foi desligado: a autorização não está mais completa.";
    }
    log_admin(
        &client,
        user.id,
        "checklist_updated",
        json!({ "item": input.item, "recorded": input.on.is_some(), "complete": client.checklist_complete() }),
    )
    .await?;

    Ok(Redirect::back().with("status", message))
}
