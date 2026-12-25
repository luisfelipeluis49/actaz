//! "Abrir teor" (#81 J3). Requires `law.domicilio.open`, a visible linked case, the user registered as a
//! representative of the company, and the blocking confirmation (`confirmed` plus the exact text shown).

use laravel::auth::Authenticated;
use laravel::container::Inject;
use laravel::prelude::*;

use super::communications::open_blockers;
use super::{communication_path, field_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioPolicy, DomicilioRepresentative, confirmation_text,
};
use crate::services::domicilio::DomicilioApi;
use crate::services::domicilio::opening::{Opened, open};
use crate::services::domicilio::outcomes::Applied;

#[laravel::input]
#[validate(authenticated)]
pub struct OpeningInput {
    #[validate(accepted.message("Confirme o registro de ciência para abrir a comunicação."))]
    pub confirmed: bool,
}

fn now_message(applied: &Applied) -> &'static str {
    match applied {
        Applied::DeadlineCreated(_) | Applied::DeadlineUpdated(_) => "Ciência registrada e prazo criado.",
        Applied::DeadlineKept(_) => {
            "Ciência registrada. O prazo deste ato já existe e a data dele foi mantida: confira se ela está certa."
        }
        Applied::DeadlineFailed => "Ciência registrada, mas o prazo não foi criado: crie-o manualmente agora.",
        _ => "Ciência registrada.",
    }
}

fn before_message(applied: &Applied) -> &'static str {
    match applied {
        Applied::DeadlineCreated(_) | Applied::DeadlineUpdated(_) => {
            "A ciência já tinha sido registrada no Domicílio; o prazo foi criado a partir dela."
        }
        Applied::DeadlineKept(_) => {
            "A ciência já tinha sido registrada no Domicílio. O prazo deste ato já existe e a data dele foi mantida: \
             confira se ela está certa."
        }
        Applied::DeadlineFailed => {
            "A ciência já tinha sido registrada no Domicílio, mas o prazo não foi criado: crie-o manualmente agora."
        }
        _ => "A ciência já tinha sido registrada no Domicílio.",
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    api: Inject<dyn DomicilioApi>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let communication = DomicilioCommunication::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(DomicilioPolicy::open, &communication).await?;
    request.validate::<OpeningInput>().await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, communication.domicilio_client_id).await?;

    if let Some(blocker) = open_blockers(&user, &client, &communication).await?.first() {
        return Err(field_error("confirmed", blocker));
    }
    let Some(representative) = DomicilioRepresentative::for_user(client.id, user.id).await? else {
        return Err(field_error(
            "confirmed",
            "Você não está cadastrado como representante desta empresa.",
        ));
    };

    let text = confirmation_text(&client, &communication);
    let path = communication_path(communication.id);
    let result = Box::pin(open(&*api, &client, communication, &user, &representative, text)).await?;

    let message = match result {
        Err(reason) => return Err(field_error("confirmed", &reason)),
        Ok(Opened::Now(applied)) => now_message(&applied),
        Ok(Opened::Before(applied)) => before_message(&applied),
    };
    Ok(Redirect::to(path).with("status", message))
}
