//! Domicílio Judicial Eletrônico for client companies (Jurídico > Domicílio, #82, ADR 0020).
//! Behaviour: `docs/domain/domicilio.md`.
//!
//! Pages never receive a credential, a CPF (only its last two digits) or the full text of an unopened
//! communication. Every administrative change is logged under `domicilio.admin.*` (kept 5 years, #81 J6).

pub mod checklists;
pub mod clients;
pub mod communications;
pub mod connection_tests;
pub mod credentials;
pub mod justification_tasks;
pub mod monitoring;
pub mod openings;
pub mod representatives;

use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::domicilio::{DomicilioClient, SUBJECT_CLIENT};
use crate::models::record_activity;

pub const INDEX_PATH: &str = "/erp/juridico/domicilio";

pub fn client_path(id: i64) -> String {
    format!("{INDEX_PATH}/{id}")
}

pub fn communication_path(id: i64) -> String {
    format!("{INDEX_PATH}/comunicacoes/{id}")
}

/// Logs an administrative operation on a client company: ids and field names only, never values.
pub async fn log_admin(
    client: &DomicilioClient,
    user_id: i64,
    action: &str,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    let mut metadata = metadata;
    metadata["contact_id"] = json!(client.contact_id);
    record_activity(
        Some(client.firm_id),
        Some(user_id),
        &format!("{}{action}", crate::services::retention::DOMICILIO_ADMIN_PREFIX),
        Some(SUBJECT_CLIENT),
        Some(client.id),
        metadata,
    )
    .await?;
    Ok(())
}

pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
