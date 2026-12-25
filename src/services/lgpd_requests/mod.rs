mod correction;
pub mod deletion;
pub mod export;
mod export_flow;
mod export_job;
mod intake;
mod interim;
mod response;
mod rotation;
mod status;
pub mod zip;

pub use correction::{execute_consent_revocation, record_correction};
pub use export_flow::{download_export, enqueue_export};
pub use export_job::GenerateLgpdExport;
pub use intake::{create_portal_request, create_staff_request, verify_identity};
pub use interim::{interim_template, send_interim_response};
pub use response::{default_response_template, deletion_response_templates, send_response};
pub use rotation::{purge_expired, rotate_encrypted_fields};
pub use status::update_status;

use laravel::crypt;
use laravel::db::Transaction;
use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::models::DataSubjectRequest;

pub const LEGAL_DUE_DAYS: i64 = 15;
pub const PORTAL_HOURLY_REQUEST_CAP: i64 = 5;

/// The request being acted on, the staff actor, and the revision the actor saw.
#[derive(Clone, Copy)]
pub(crate) struct RequestAction {
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
}

impl RequestAction {
    pub(crate) fn new(firm_id: i64, request_id: i64, actor_user_id: i64, expected_revision: i64) -> Self {
        Self {
            firm_id,
            request_id,
            actor_user_id,
            expected_revision,
        }
    }
}

/// The 409 returned when a request was changed by another user since the actor loaded it.
pub(crate) fn revision_conflict() -> laravel::Error {
    laravel::abort_with(
        409,
        "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
    )
}

pub(crate) async fn enable_crm_erasure_in(tx: &mut Transaction<'_>) -> laravel::Result<String> {
    let previous = tx
        .query("SELECT current_setting('actaz.crm_erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.crm_erasure', 'on', true)")
        .select_one()
        .await?;
    Ok(previous)
}

pub(crate) async fn restore_crm_erasure_in(tx: &mut Transaction<'_>, previous: &str) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.crm_erasure', $1, true)")
        .bind(previous)
        .select_one()
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_event_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: Option<i64>,
    actor_kind: &str,
    event_type: &str,
    from_status: Option<&str>,
    to_status: Option<&str>,
    summary: Option<&str>,
) -> laravel::Result<()> {
    let summary_encrypted = summary.map(crypt::encrypt_string).transpose()?;
    tx.query(
        "INSERT INTO data_subject_request_events
         (firm_id, request_id, actor_user_id, actor_kind, event_type, from_status, to_status, summary_encrypted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(firm_id)
    .bind(request_id)
    .bind(actor_user_id)
    .bind(actor_kind)
    .bind(event_type)
    .bind(from_status)
    .bind(to_status)
    .bind(summary_encrypted)
    .insert()
    .await?;
    Ok(())
}

pub fn compute_due_on(received_on: Date) -> laravel::Result<Date> {
    received_on
        .checked_add(LEGAL_DUE_DAYS.days())
        .map_err(|_| laravel::abort(500))
}

pub(super) async fn find_for_firm(firm_id: i64, request_id: i64) -> laravel::Result<DataSubjectRequest> {
    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
