//! "Abrir teor da comunicação" (#81 J3): the only code that calls [`DomicilioApi::open`], which **registers ciência
//! in the client company's name**. Called by `law::domicilio_openings::store` after the lawyer confirmed Gemini's
//! warning text. Order matters:
//!
//! 1. claim the row atomically, so a double click or two lawyers never send two requests;
//! 2. call the API with the lawyer's CPF in `On-behalf-Of`;
//! 3. write the immutable opening log (user, CPF, client CNPJ, communication id, act type, UTC instant and the
//!    court-local instant from the #103 G1 zone resolver) **before** anything else, so the record that ciência was
//!    taken can never be lost;
//! 4. create the deadline right away through the normal path ([`outcomes`]). When that fails, the communication gets a
//!    critical alert and the lawyer reads it at once: the court counts from now on.

use laravel::db;
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;

use super::counting::{court_for_zone, linked_case};
use super::outcomes::{self, Applied};
use super::sync::{auth_for, ensure_tenant};
use super::{CommunicationContent, DomicilioApi, ListQuery, OpenResult};
use crate::models::court::time_zone_for;
use crate::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioRepresentative,
    NewOpening, OPENING_ALREADY_OPENED, OPENING_FAILED, OPENING_OPENED, OUTCOME_CITATION_NOT_CONFIRMED,
    OUTCOME_PENDING, STATUS_AWARE, SUBJECT_COMMUNICATION, UNREADABLE_PROCESS,
};
use crate::models::{User, record_activity};

/// A claim older than this is considered abandoned (the request died mid-way) and may be taken again.
const CLAIM_MINUTES: i64 = 5;

const NO_CREDENTIALS: &str = "Cadastre as credenciais da API desta empresa antes de abrir comunicações.";
const ALREADY_CLAIMED: &str = "Esta comunicação já foi aberta ou está sendo aberta por outra pessoa.";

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
    // Before anything goes out: an opening cannot be taken back.
    let Ok(process) = communication.process_number().map(str::to_string) else {
        return Ok(Err(UNREADABLE_PROCESS.to_string()));
    };
    let auth = match claim_and_authenticate(api, client, &communication, representative).await? {
        Ok(auth) => auth,
        Err(message) => return Ok(Err(message)),
    };
    // Read before the request: after it nothing may stand between the ciência and its log.
    let zone = court_zone(&communication).await?;
    let result = api.open(&auth, &process, &communication.source_id).await;
    let ctx = OpeningCtx {
        client,
        communication: &communication,
        user,
        cpf: &auth.on_behalf_of,
        confirmation_text,
        stamp: CourtStamp::now(zone)?,
    };
    let recorded = match ctx.record_result(result).await? {
        Ok(recorded) => recorded,
        Err(message) => return Ok(Err(message)),
    };
    let stamp = ctx.stamp;
    let opened = finish_opening(api, &auth, client, user, communication, stamp, recorded).await?;
    Ok(Ok(opened))
}

/// Claims the row (one request wins) and authenticates; the claim is released when the tenant lookup fails.
async fn claim_and_authenticate(
    api: &dyn DomicilioApi,
    client: &DomicilioClient,
    communication: &DomicilioCommunication,
    representative: &DomicilioRepresentative,
) -> laravel::Result<Result<super::ApiAuth, String>> {
    let Some(mut credential) = DomicilioCredential::for_client(client.id).await? else {
        return Ok(Err(NO_CREDENTIALS.to_string()));
    };
    let mut auth = match auth_for(client, &credential, representative) {
        Ok(auth) => auth,
        Err(reason) => return Ok(Err(reason.to_string())),
    };
    if !claim(communication).await? {
        return Ok(Err(ALREADY_CLAIMED.to_string()));
    }
    if let Err(message) = ensure_tenant(api, &mut auth, &mut credential).await? {
        release(communication).await?;
        return Ok(Err(message));
    }
    Ok(Ok(auth))
}

/// What the API returned once the opening log is written.
struct Recorded {
    content: Option<CommunicationContent>,
    /// HTTP 422: ciência had already been taken elsewhere.
    already: bool,
}

/// Ciência happened (now, or earlier in the portal when HTTP 422), so the deadline must exist.
fn outcome_after_ciencia(outcome: &str) -> String {
    match outcome {
        OUTCOME_CITATION_NOT_CONFIRMED => OUTCOME_PENDING.to_string(),
        other => other.to_string(),
    }
}

/// Stores the opened state on the communication, logs it and creates the deadline right away.
async fn finish_opening(
    api: &dyn DomicilioApi,
    auth: &super::ApiAuth,
    client: &DomicilioClient,
    user: &User,
    mut communication: DomicilioCommunication,
    stamp: CourtStamp,
    recorded: Recorded,
) -> laravel::Result<Opened> {
    let Recorded { content, already } = recorded;
    let portal_ciencia_on = if already {
        ciencia_taken_elsewhere(api, auth, &communication, &stamp.zone).await
    } else {
        communication.portal_ciencia_on
    };
    let outcome = outcome_after_ciencia(&communication.outcome);
    update!(communication {
        opened_at: Some(stamp.opened_at),
        opened_by_id: Some(user.id),
        content: content,
        portal_status: STATUS_AWARE.to_string(),
        portal_ciencia_on: portal_ciencia_on,
        outcome: outcome,
    })
    .await?;
    let opening_result = if already {
        OPENING_ALREADY_OPENED
    } else {
        OPENING_OPENED
    };
    let metadata = json!({ "result": opening_result, "court_time_zone": stamp.zone });
    log(&communication, user, "domicilio.opened", metadata).await?;

    let applied = deadline_after_ciencia(client, &communication, user.id).await?;
    Ok(if already {
        Opened::Before(applied)
    } else {
        Opened::Now(applied)
    })
}

/// The deadline must exist now. When it can't be stored, the alert must.
async fn deadline_after_ciencia(
    client: &DomicilioClient,
    communication: &DomicilioCommunication,
    user_id: i64,
) -> laravel::Result<Applied> {
    match Box::pin(outcomes::apply(client, communication, Some(user_id))).await {
        Ok(applied) => Ok(applied),
        Err(error) => {
            tracing::error!(communication_id = communication.id, %error, "no deadline after a ciência");
            outcomes::deadline_missing(communication, user_id).await
        }
    }
}

/// The instant of the opening and its court-local rendering (#103 G1 zone resolver).
struct CourtStamp {
    opened_at: laravel::time::Timestamp,
    court_local_at: String,
    zone: String,
    court_local_date: laravel::time::civil::Date,
}

impl CourtStamp {
    fn now(zone: String) -> laravel::Result<Self> {
        let now = laravel::now();
        let local = now.in_tz(&zone)?;
        Ok(Self {
            opened_at: now.timestamp(),
            court_local_at: local.to_string(),
            court_local_date: local.date(),
            zone,
        })
    }
}

async fn court_zone(communication: &DomicilioCommunication) -> laravel::Result<String> {
    let legal_case = linked_case(communication).await?;
    let court = court_for_zone(communication, legal_case.as_ref()).await?;
    time_zone_for(&court).await
}

struct OpeningCtx<'a> {
    client: &'a DomicilioClient,
    communication: &'a DomicilioCommunication,
    user: &'a User,
    cpf: &'a str,
    confirmation_text: String,
    stamp: CourtStamp,
}

impl OpeningCtx<'_> {
    fn row(&self, result: &'static str, http_status: Option<u16>) -> NewOpening<'_> {
        NewOpening {
            client: self.client,
            communication: self.communication,
            user_id: self.user.id,
            cpf: self.cpf,
            opened_at: self.stamp.opened_at,
            court_local_at: self.stamp.court_local_at.clone(),
            court_time_zone: self.stamp.zone.clone(),
            court_local_date: self.stamp.court_local_date,
            http_status,
            result,
            confirmation_text: self.confirmation_text.clone(),
        }
    }

    /// Writes the immutable opening log for the API result: `(content, already_opened)`, or the user message on failure.
    async fn record_result(
        &self,
        result: Result<OpenResult, super::ApiError>,
    ) -> laravel::Result<Result<Recorded, String>> {
        match result {
            Err(error) => {
                DomicilioOpening::record(self.row(OPENING_FAILED, error.http_status)).await?;
                release(self.communication).await?;
                let metadata = json!({ "http_status": error.http_status });
                log(self.communication, self.user, "domicilio.opening_failed", metadata).await?;
                Ok(Err(error.message_pt()))
            }
            Ok(OpenResult::Opened(content)) => {
                DomicilioOpening::record(self.row(OPENING_OPENED, Some(200))).await?;
                Ok(Ok(Recorded {
                    content: Some(content),
                    already: false,
                }))
            }
            Ok(OpenResult::AlreadyOpened) => {
                DomicilioOpening::record(self.row(OPENING_ALREADY_OPENED, Some(422))).await?;
                Ok(Ok(Recorded {
                    content: None,
                    already: true,
                }))
            }
        }
    }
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
