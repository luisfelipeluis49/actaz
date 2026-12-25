//! Checks a saved WhatsApp connection with Meta and records the answer (ADR 0057). The calls are made outside any
//! database transaction, and the answer is written only while the connection is still the one that was checked.

use std::time::Duration;

use laravel::db;

use crate::models::{WhatsappConnection, record_activity};
use crate::services::whatsapp::WhatsappTransport;
use crate::services::whatsapp::meta::{CheckFailure, CheckReport, CheckTarget, check_at_meta};

/// All calls of one check together; each one also has the time limit of the transport.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Another firm has already shown that this number is its own.
pub async fn is_number_claimed(firm_id: i64, phone_number_id: &str) -> laravel::Result<bool> {
    Ok(WhatsappConnection::query()
        .filter(
            WhatsappConnection::phone_number_id.eq(phone_number_id)
                & WhatsappConnection::firm_id.ne(firm_id)
                & WhatsappConnection::number_verified_at.is_not_null(),
        )
        .first()
        .await?
        .is_some())
}

/// Asks Meta about the connection and records what it answered. `true` when the connection is up afterwards.
/// Never for one whose token cannot be read.
pub async fn check_connection(
    conn: &WhatsappConnection,
    user_id: i64,
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
) -> laravel::Result<bool> {
    let report = ask_meta(conn, transport, graph_base_url).await;
    record_and_log(conn, user_id, report).await
}

/// The same questions right after a registration that Meta `accepted`, or whose outcome is unknown.
pub(super) async fn check_after_registration(
    conn: &WhatsappConnection,
    user_id: i64,
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
    accepted: bool,
) -> laravel::Result<bool> {
    let mut report = ask_meta(conn, transport, graph_base_url).await;
    report.failure = report.failure.map(|failure| match failure {
        CheckFailure::NumberNotRegistered if accepted => CheckFailure::RegistrationPending,
        // Nothing new is known, and the page has to keep the field for the same PIN.
        failure if !accepted && failure.is_transient() => CheckFailure::NumberNotRegistered,
        failure => failure,
    });
    record_and_log(conn, user_id, report).await
}

async fn record_and_log(conn: &WhatsappConnection, user_id: i64, report: CheckReport) -> laravel::Result<bool> {
    let report = without_claimed_number(conn, report).await?;
    let (report, connected) = match record(conn, &report).await {
        Err(error) if is_unique_violation(&error) => {
            let report = claimed(report);
            let connected = record(conn, &report).await?;
            (report, connected)
        }
        outcome => (report, outcome?),
    };
    log_check(conn, user_id, report.failure).await?;
    Ok(connected)
}

/// The callers refuse a connection whose token cannot be read before they ask Meta anything (#519).
pub(super) fn target<'a>(conn: &'a WhatsappConnection, graph_base_url: &'a str) -> CheckTarget<'a> {
    CheckTarget {
        graph_base_url,
        waba_id: &conn.waba_id,
        phone_number_id: &conn.phone_number_id,
        access_token: conn.read_access_token().ok().flatten().unwrap_or_default(),
    }
}

async fn ask_meta(conn: &WhatsappConnection, transport: &dyn WhatsappTransport, graph_base_url: &str) -> CheckReport {
    let target = target(conn, graph_base_url);
    tokio::time::timeout(CHECK_TIMEOUT, check_at_meta(transport, &target))
        .await
        .unwrap_or_else(|_| CheckReport {
            failure: Some(CheckFailure::Network),
            ..CheckReport::default()
        })
}

fn claimed(report: CheckReport) -> CheckReport {
    CheckReport {
        number: None,
        failure: Some(CheckFailure::NumberClaimed),
        ..report
    }
}

async fn without_claimed_number(conn: &WhatsappConnection, report: CheckReport) -> laravel::Result<CheckReport> {
    if report.number.is_some() && is_number_claimed(conn.firm_id, &conn.phone_number_id).await? {
        return Ok(claimed(report));
    }
    Ok(report)
}

/// A connection that was up stays up when Meta could not be asked: nothing is known to be wrong with it.
fn next_status(conn: &WhatsappConnection, failure: Option<CheckFailure>) -> &'static str {
    match failure {
        None => "connected",
        Some(failure) if failure.is_transient() && conn.status == "connected" => "connected",
        Some(_) => "error",
    }
}

/// `false` when the connection is not up, or was changed while Meta was being asked.
async fn record(conn: &WhatsappConnection, report: &CheckReport) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let status = next_status(conn, report.failure);
    let code = report.failure.map(CheckFailure::code);
    let number = report.number.as_ref();
    let verified_at = number.map(|_| now);
    let verified_name = number.and_then(|number| number.verified_name.clone());
    let meta_phone = number.and_then(|number| number.display_phone_number.clone());
    let subscribed_at = (report.subscribed == Some(true)).then_some(now);
    let unsubscribed = report.subscribed == Some(false);
    let (id, firm_id, revision) = (conn.id, conn.firm_id, conn.revision);
    let written = db::query!(
        "UPDATE whatsapp_connections
         SET status = {status}, last_error_code = {code}, checked_at = {now}, updated_at = {now},
             number_verified_at = COALESCE({verified_at}, number_verified_at),
             verified_name = COALESCE({verified_name}, verified_name),
             meta_display_phone = COALESCE({meta_phone}, meta_display_phone),
             app_name = COALESCE({report.app_name}, app_name),
             subscribed_at = CASE WHEN {unsubscribed} THEN NULL ELSE COALESCE({subscribed_at}, subscribed_at) END
         WHERE id = {id} AND firm_id = {firm_id} AND revision = {revision}"
    )
    .update()
    .await?;
    Ok(written == 1 && status == "connected")
}

/// Only the firm and the reason: never a token, a number or what Meta wrote.
async fn log_check(conn: &WhatsappConnection, user_id: i64, failure: Option<CheckFailure>) -> laravel::Result<()> {
    let result = failure.map_or("ok", CheckFailure::code);
    if failure.is_some() {
        tracing::warn!(firm_id = conn.firm_id, result, "whatsapp connection check did not pass");
    }
    record_activity(
        Some(conn.firm_id),
        Some(user_id),
        "whatsapp.connection.checked",
        Some("whatsapp_connection"),
        Some(conn.id),
        serde_json::json!({ "result": result }),
    )
    .await?;
    Ok(())
}

fn is_unique_violation(error: &laravel::Error) -> bool {
    error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .and_then(|server| server.code.as_deref())
        .is_some_and(|code| code == "23505")
}
