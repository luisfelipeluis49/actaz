//! Provider-agnostic trait and transport types supporting both Sandbox (Sefin Nacional)
//! and Validate-Only (São Paulo `TesteEnvioLoteRPS`) NFS-e providers (#439, ADR 0086).

use std::future::Future;
use std::pin::Pin;

use laravel::time::Timestamp;
use serde::Serialize;

use crate::services::certificates::LoadedA1Certificate;

use super::xml::{IbsCbsClassification, TakerData};

/// Target tax-authority environment (`homologacao` = test mode, `producao` = real legal validity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NfseEnvironment {
    Homologacao,
    Producao,
}

impl NfseEnvironment {
    pub fn from_db(value: &str) -> Self {
        if value == "producao" {
            Self::Producao
        } else {
            Self::Homologacao
        }
    }

    pub const fn as_db(self) -> &'static str {
        match self {
            Self::Homologacao => "homologacao",
            Self::Producao => "producao",
        }
    }

    /// Official Sefin Nacional `<tpAmb>` value: `1` = Produção, `2` = Homologação.
    pub const fn tp_amb(self) -> &'static str {
        match self {
            Self::Producao => "1",
            Self::Homologacao => "2",
        }
    }
}

/// How a provider behaves when `environment == Homologacao`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestModeCapability {
    /// Official isolated sandbox that issues non-binding test notes (e.g. Sefin Nacional Produção Restrita).
    Sandbox,
    /// Production validation endpoint that checks rules/schema without creating a note (e.g. São Paulo `TesteEnvioLoteRPS`).
    ValidateOnly,
}

/// Provider-agnostic emission payload built from the invoice, firm settings, and customer data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfseEmissionPayload {
    pub environment: NfseEnvironment,
    pub issued_at_iso: String,
    pub competence_date: String,
    pub document_series: String,
    pub document_number: i64,
    pub municipality_ibge: String,
    pub issuer_cnpj: String,
    pub municipal_registration: Option<String>,
    pub op_simp_nac: String,
    pub reg_ap_trib_sn: Option<String>,
    pub reg_esp_trib: String,
    pub taker: Option<TakerData>,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs: Option<IbsCbsClassification>,
    pub public_body_payer: bool,
    pub service_description: String,
    pub service_gross_cents: i64,
    pub iss_retained: bool,
    pub iss_rate_bps: Option<i32>,
    pub irrf_cents: i64,
    pub csrf_cents: i64,
}

pub struct EmitDpsRequest<'a> {
    pub environment: NfseEnvironment,
    pub dps_id: &'a str,
    pub signed_xml: &'a str,
    pub cert: &'a LoadedA1Certificate,
}

/// Authorized NFS-e returned by the tax authority. `nfse_number` stays `None` when the XML lacks
/// `<nNFSe>` (never falls back to the 50-char `access_key` inside a `VARCHAR(40)` column).
/// `issued_at` and `issued_on_date` stay `None` when `dhProc`/`dhEmi` is missing or unreadable so
/// the authorized XML is still stored while the invoice mirror waits (M4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedNote {
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub issued_at: Option<Timestamp>,
    /// Fiscal issue date (`YYYY-MM-DD`) taken verbatim as written in the note's own XML
    /// (preserving the issuer's local timezone rather than converting to UTC-3).
    pub issued_on_date: Option<String>,
    pub xml: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmitDpsOutcome {
    /// Provider issued and authorized a note (either in Sandbox or Produção).
    Authorized(AuthorizedNote),
    /// Provider test mode validated the submission without creating a note (e.g. São Paulo `TesteEnvioLoteRPS`).
    ValidatedOnly { summary: String, raw_xml: String },
    /// Provider explicitly rejected the submission with a business error (never duplicate/transport errors).
    Rejected { code: String, message: String },
}

pub struct QueryDpsRequest<'a> {
    pub environment: NfseEnvironment,
    pub dps_id: &'a str,
    pub issuer_cnpj: &'a str,
    pub issuer_im: Option<&'a str>,
    pub document_series: &'a str,
    pub document_number: i64,
    pub cert: &'a LoadedA1Certificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryDpsOutcome {
    Found(AuthorizedNote),
    NotFound,
}

pub struct CancelNfseRequest<'a> {
    pub environment: NfseEnvironment,
    pub access_key: Option<&'a str>,
    pub nfse_number: Option<&'a str>,
    pub issuer_cnpj: &'a str,
    pub issuer_im: Option<&'a str>,
    pub reason_code: &'a str,
    pub reason_text: &'a str,
    pub event_at_iso: &'a str,
    pub cert: &'a LoadedA1Certificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CancelNfseOutcome {
    Cancelled { event_xml: String },
    Rejected { code: String, message: String },
}

pub struct QueryCancellationRequest<'a> {
    pub environment: NfseEnvironment,
    pub access_key: Option<&'a str>,
    pub nfse_number: Option<&'a str>,
    pub issuer_cnpj: &'a str,
    pub issuer_im: Option<&'a str>,
    pub cert: &'a LoadedA1Certificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryCancellationOutcome {
    Cancelled { event_xml: String },
    NotFound,
}

/// Transport/network/ambiguous failure modes. Timeouts and ambiguous responses MUST put the note in `incerta` / `cancelando`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NfseTransportError {
    #[error("provider request timed out")]
    Timeout,
    #[error("ambiguous provider response: {0}")]
    Ambiguous(String),
    #[error("provider transport configuration error: {0}")]
    Config(String),
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Provider abstraction for Brazilian NFS-e tax authorities (`SefinNacionalProvider`, `SaoPauloNfseProvider`, `FakeNfseProvider`).
pub trait NfseProvider: Send + Sync {
    fn code(&self) -> &'static str;

    fn test_mode_capability(&self) -> TestModeCapability;

    /// Computes the provider's deterministic idempotency identifier for one invoice attempt.
    fn deterministic_document_id(&self, payload: &NfseEmissionPayload) -> Result<String, NfseTransportError>;

    /// Builds and digitally signs the provider-specific emission XML prior to transmission.
    fn build_and_sign_emission(
        &self,
        payload: &NfseEmissionPayload,
        document_id: &str,
        cert: &LoadedA1Certificate,
    ) -> Result<String, NfseTransportError>;

    fn emit_dps<'a>(&'a self, request: EmitDpsRequest<'a>)
    -> BoxFuture<'a, Result<EmitDpsOutcome, NfseTransportError>>;

    fn query_by_dps_id<'a>(
        &'a self,
        request: QueryDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryDpsOutcome, NfseTransportError>>;

    fn cancel_nfse<'a>(
        &'a self,
        request: CancelNfseRequest<'a>,
    ) -> BoxFuture<'a, Result<CancelNfseOutcome, NfseTransportError>>;

    /// Queries the provider for a previously submitted cancellation whose response was lost.
    fn query_cancellation_event<'a>(
        &'a self,
        request: QueryCancellationRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryCancellationOutcome, NfseTransportError>>;
}
