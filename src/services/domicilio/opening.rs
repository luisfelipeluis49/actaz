//! "Abrir teor da comunicação" (#81 J3): the only code that calls [`DomicilioApi::open`], which **registers ciência
//! in the client company's name**. Called by `law::domicilio_openings::store` after the lawyer confirmed Gemini's
//! warning text. Order matters:
//!
//! 1. claim the row atomically, so a double click or two lawyers never send two requests;
//! 2. call the API with the lawyer's CPF in `On-behalf-Of`;
//! 3. write the immutable opening log (user, CPF, client CNPJ, communication id, act type, UTC instant and the
//!    court-local instant from the #103 G1 zone resolver) **before** anything else, so the record that ciência was
//!    taken can never be lost;
//! 4. create the deadline right away through the normal path ([`outcomes`]).

use laravel::db;
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;

use super::outcomes::{self, Applied};
use super::sync::auth_for;
use super::{DomicilioApi, ListQuery, OpenResult};
use crate::models::court::time_zone_for;
use crate::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioRepresentative,
    NewOpening, OPENING_ALREADY_OPENED, OPENING_FAILED, OPENING_OPENED, OUTCOME_CITATION_NOT_CONFIRMED,
    OUTCOME_PENDING, STATUS_AWARE, SUBJECT_COMMUNICATION,
};
use crate::models::{User, record_activity};

/// A claim older than this is considered abandoned (the request died mid-way) and may be taken again.
const CLAIM_MINUTES: i64 = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// Ciência registered now; the deadline step's result.
    Now(Applied),
    /// HTTP 422: ciência had already been taken elsewhere; the deadline step's result.
    Before(Applied),
}

/// Opens one communication. `Err(message)` is a pt-BR reason for the user (nothing was opened, or the API failed);
/// the outer `Result` is a database error.
pub async fn open(
    api: &dyn DomicilioApi,
    client: &DomicilioClient,
    communication: DomicilioCommunication,
    user: &User,
    representative: &DomicilioRepresentative,
    confirmation_text: String,
) -> laravel::Result<Result<Opened, String>> {
    let Some(mut credential) = DomicilioCredential::for_client(client.id).await? else {
        return Ok(Err(
            "Cadastre as credenciais da API desta empresa antes de abrir comunicações.".to_string(),
        ));
    };
    if !claim(&communication).await? {
        return Ok(Err(
            "Esta comunicação já foi aberta ou está sendo aberta por outra pessoa.".to_string(),
        ));
    }

    let mut auth = auth_for(client, &credential, representative);
    if auth.tenant_id.is_none() {
        match api.whoami(&auth).await {
            Ok(tenant) => {
                update!(credential {
                    tenant_id: Some(tenant.clone())
                })
                .await?;
                auth.tenant_id = Some(tenant);
            }
            Err(error) => {
                release(&communication).await?;
                return Ok(Err(error.message_pt()));
            }
        }
    }

    let process = communication.process_number();
    let result = api.open(&auth, &process, &communication.source_id).await;

    let legal_case = outcomes::linked_case(&communication).await?;
    let court = outcomes::court_of(&communication, legal_case.as_ref());
    let zone = time_zone_for(&court).await?;
    let now = laravel::now();
    let local = now.in_tz(&zone)?;
    let opening = |result: &'static str, http_status: Option<u16>| NewOpening {
        client,
        communication: &communication,
        user_id: user.id,
        cpf: representative.cpf.as_str(),
        opened_at: now.timestamp(),
        court_local_at: local.to_string(),
        court_time_zone: zone.clone(),
        court_local_date: local.date(),
        http_status,
        result,
        confirmation_text: confirmation_text.clone(),
    };

    let (content, already) = match result {
        Err(error) => {
            DomicilioOpening::record(opening(OPENING_FAILED, error.http_status)).await?;
            release(&communication).await?;
            log(
                &communication,
                user,
                "domicilio.opening_failed",
                json!({ "http_status": error.http_status }),
            )
            .await?;
            return Ok(Err(error.message_pt()));
        }
        Ok(OpenResult::Opened(content)) => {
            DomicilioOpening::record(opening(OPENING_OPENED, Some(200))).await?;
            (Some(content), false)
        }
        Ok(OpenResult::AlreadyOpened) => {
            DomicilioOpening::record(opening(OPENING_ALREADY_OPENED, Some(422))).await?;
            (None, true)
        }
    };

    let mut communication = communication;
    let outcome = if communication.outcome == OUTCOME_CITATION_NOT_CONFIRMED && !already {
        // The portal still let the citation be opened: ciência happened, so the deadline exists (earlier-date rule).
        OUTCOME_PENDING.to_string()
    } else {
        communication.outcome.clone()
    };
    let portal_ciencia_on = if already {
        ciencia_taken_elsewhere(api, &auth, &communication, &zone).await
    } else {
        communication.portal_ciencia_on
    };
    update!(communication {
        opened_at: Some(now.timestamp()),
        opened_by_id: Some(user.id),
        content: content,
        portal_status: STATUS_AWARE.to_string(),
        portal_ciencia_on: portal_ciencia_on,
        outcome: outcome,
    })
    .await?;
    log(
        &communication,
        user,
        "domicilio.opened",
        json!({ "result": if already { OPENING_ALREADY_OPENED } else { OPENING_OPENED }, "court_time_zone": zone }),
    )
    .await?;

    let applied = outcomes::apply(client, communication, Some(user.id)).await?;
    Ok(Ok(if already {
        Opened::Before(applied)
    } else {
        Opened::Now(applied)
    }))
}

/// `UPDATE … WHERE opened_at IS NULL AND (no claim or a stale one)`: exactly one request wins.
async fn claim(communication: &DomicilioCommunication) -> laravel::Result<bool> {
    let id = communication.id;
    let firm_id = communication.firm_id;
    let now = laravel::now().timestamp();
    let stale = laravel::now()
        .checked_sub(CLAIM_MINUTES.minutes())
        .map(|t| t.timestamp())
        .unwrap_or(now);
    let claimed = db::query!(
        "UPDATE domicilio_communications SET opening_claimed_at = {now} \
         WHERE id = {id} AND firm_id = {firm_id} AND opened_at IS NULL \
         AND (opening_claimed_at IS NULL OR opening_claimed_at < {stale})"
    )
    .update()
    .await?;
    Ok(claimed == 1)
}

async fn release(communication: &DomicilioCommunication) -> laravel::Result<()> {
    let id = communication.id;
    db::query!("UPDATE domicilio_communications SET opening_claimed_at = NULL WHERE id = {id} AND opened_at IS NULL")
        .update()
        .await?;
    Ok(())
}

/// The date of a ciência taken before ActaZ's opening (HTTP 422): the listed `dataCiente` if already known, else
/// re-listed from the sending date; if still unknown, the sending date itself, the earliest possible ciência (and so
/// the earliest fatal date).
async fn ciencia_taken_elsewhere(
    api: &dyn DomicilioApi,
    auth: &super::ApiAuth,
    communication: &DomicilioCommunication,
    zone: &str,
) -> Option<laravel::time::civil::Date> {
    if communication.portal_ciencia_on.is_some() {
        return communication.portal_ciencia_on;
    }
    let to = communication
        .sent_on
        .checked_add(6.days())
        .unwrap_or(communication.sent_on);
    let query = ListQuery {
        from: communication.sent_on,
        to,
    };
    let listed = api.list(auth, &query).await.ok().and_then(|items| {
        items
            .into_iter()
            .find(|item| item.source_id == communication.source_id)
            .and_then(|item| item.aware)
            .map(|aware| aware.date_in(zone))
    });
    Some(listed.unwrap_or(communication.sent_on))
}

async fn log(
    communication: &DomicilioCommunication,
    user: &User,
    action: &str,
    mut metadata: serde_json::Value,
) -> laravel::Result<()> {
    metadata["domicilio_client_id"] = json!(communication.domicilio_client_id);
    metadata["legal_case_id"] = json!(communication.legal_case_id);
    metadata["communication_type"] = json!(communication.communication_type);
    record_activity(
        Some(communication.firm_id),
        Some(user.id),
        action,
        Some(SUBJECT_COMMUNICATION),
        Some(communication.id),
        metadata,
    )
    .await?;
    Ok(())
}
