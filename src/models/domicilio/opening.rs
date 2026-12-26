//! The append-only log of "Abrir teor" in the Domicílio Judicial Eletrônico (J3).

use laravel::model::{create, model};
use laravel::time::{Timestamp, civil};

use super::{DomicilioClient, DomicilioCommunication};
use crate::support::lenient_encrypted::LenientEncrypted;

/// One "Abrir teor" (J3). Append-only: a trigger refuses UPDATE and DELETE outside a retention transaction.
#[model]
pub struct DomicilioOpening {
    pub id: i64,
    pub firm_id: i64,
    pub domicilio_client_id: i64,
    pub domicilio_communication_id: i64,
    /// `None` once the member was removed; `user_pseudonym` then identifies them (#81 I11, ADR 0019).
    pub user_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub cpf: LenientEncrypted<String>,
    pub user_pseudonym: Option<String>,
    pub client_cnpj: String,
    pub source_id: String,
    pub communication_type: String,
    pub opened_at_utc: Timestamp,
    /// The opening instant in the court's zone (CPC Art. 213 p.u.; #103 G1), RFC 3339 with offset.
    pub court_local_at: String,
    pub court_time_zone: String,
    pub court_local_date: civil::Date,
    pub http_status: Option<i32>,
    /// `opened`, `already_opened` (HTTP 422: ciência taken elsewhere) or `failed`.
    pub result: String,
    pub confirmation_text: String,
}

pub const OPENING_OPENED: &str = "opened";
pub const OPENING_ALREADY_OPENED: &str = "already_opened";
pub const OPENING_FAILED: &str = "failed";

impl DomicilioOpening {
    pub async fn record(new: NewOpening<'_>) -> laravel::Result<DomicilioOpening> {
        create!(DomicilioOpening {
            firm_id: new.client.firm_id,
            domicilio_client_id: new.client.id,
            domicilio_communication_id: new.communication.id,
            user_id: Some(new.user_id),
            cpf: Some(new.cpf.to_string()),
            client_cnpj: new.client.cnpj.clone(),
            source_id: new.communication.source_id.clone(),
            communication_type: new.communication.communication_type.clone(),
            opened_at_utc: new.opened_at,
            court_local_at: new.court_local_at,
            court_time_zone: new.court_time_zone,
            court_local_date: new.court_local_date,
            http_status: new.http_status.map(i32::from),
            result: new.result.to_string(),
            confirmation_text: new.confirmation_text,
        })
        .await
    }
}

pub struct NewOpening<'a> {
    pub client: &'a DomicilioClient,
    pub communication: &'a DomicilioCommunication,
    pub user_id: i64,
    pub cpf: &'a str,
    pub opened_at: Timestamp,
    pub court_local_at: String,
    pub court_time_zone: String,
    pub court_local_date: civil::Date,
    pub http_status: Option<u16>,
    pub result: &'static str,
    pub confirmation_text: String,
}
