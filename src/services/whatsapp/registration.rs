//! Registers the number of a saved connection on the Cloud API with a PIN that ActaZ sends once and keeps nowhere
//! (ADR 0057, #519).

use std::time::Duration;

use crate::models::{WhatsappConnection, record_activity};
use crate::services::whatsapp::WhatsappTransport;
use crate::services::whatsapp::connection::{check_after_registration, target};
use crate::services::whatsapp::meta::{CheckFailure, Pin, RegisterRefusal, register_at_meta};

/// Longer than the request and the check that follows it can take together.
const REGISTRATION_LOCK: Duration = Duration::from_secs(90);

pub struct Request<'a> {
    pub firm_id: i64,
    pub user_id: i64,
    /// The revision that the person saw: the PIN must not go to a number that another tab has saved since.
    pub expected_revision: Option<i64>,
    pub pin: &'a Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Meta has the number registered. `connected` is the answer of the check that followed.
    Registered {
        connected: bool,
    },
    /// Nothing was sent: the number is registered already.
    AlreadyRegistered,
    Refused(RegisterRefusal),
    /// Nothing was sent: another request for the same firm is on its way.
    Busy,
    /// Nothing was sent: no key opens the stored token.
    TokenUnreadable,
    /// Nothing was sent: the connection is not the one, or not in the state, that the person saw.
    Changed,
}

/// One request at a time for a firm. A repeated one finds the number registered and sends nothing.
pub async fn register_number(
    request: &Request<'_>,
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
) -> laravel::Result<Outcome> {
    let name = format!("whatsapp.register_number:{}", request.firm_id);
    let outcome = laravel::cache::lock(&name, REGISTRATION_LOCK)?
        .get(async || Box::pin(register_once(request, transport, graph_base_url)).await)
        .await?;
    Ok(outcome.unwrap_or(Outcome::Busy))
}

async fn register_once(
    request: &Request<'_>,
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
) -> laravel::Result<Outcome> {
    let saved = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(request.firm_id))
        .first()
        .await?;
    let Some(conn) = saved.filter(|conn| Some(conn.revision) == request.expected_revision) else {
        return Ok(Outcome::Changed);
    };
    if let Some(outcome) = nothing_to_send(&conn) {
        return Ok(outcome);
    }
    let answer = register_at_meta(transport, &target(&conn, graph_base_url), request.pin).await;
    log_registration(&conn, request.user_id, answer).await?;
    if let Err(refusal) = answer
        && refusal != RegisterRefusal::Unconfirmed
    {
        return Ok(Outcome::Refused(refusal));
    }
    let connected = check_after_registration(&conn, request.user_id, transport, graph_base_url, answer.is_ok()).await?;
    Ok(match answer {
        Err(refusal) if !connected => Outcome::Refused(refusal),
        _ => Outcome::Registered { connected },
    })
}

fn nothing_to_send(conn: &WhatsappConnection) -> Option<Outcome> {
    if conn.read_access_token().is_err() {
        return Some(Outcome::TokenUnreadable);
    }
    let reason = conn.last_error_code.as_deref();
    if conn.status == "connected" || reason == Some(CheckFailure::RegistrationPending.code()) {
        return Some(Outcome::AlreadyRegistered);
    }
    let waits = conn.status == "error" && reason == Some(CheckFailure::NumberNotRegistered.code());
    (!waits).then_some(Outcome::Changed)
}

/// Who asked, and what became of it. Never the PIN, the number or what Meta wrote.
async fn log_registration(
    conn: &WhatsappConnection,
    user_id: i64,
    answer: Result<(), RegisterRefusal>,
) -> laravel::Result<()> {
    let result = answer.err().map_or("accepted", RegisterRefusal::code);
    record_activity(
        Some(conn.firm_id),
        Some(user_id),
        "whatsapp.number.registration",
        Some("whatsapp_connection"),
        Some(conn.id),
        serde_json::json!({ "result": result }),
    )
    .await?;
    Ok(())
}
