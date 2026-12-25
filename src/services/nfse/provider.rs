//! Provider-agnostic trait and transport types supporting both Sandbox (Sefin Nacional)
//! and Validate-Only (São Paulo `TesteEnvioLoteRPS`) NFS-e providers (#439, ADR 0086).

use std::future::Future;
use std::pin::Pin;

use laravel::time::Timestamp;
use serde::Serialize;

use crate::services::certificates::LoadedA1Certificate;
use crate::services::pdf::Document;

use super::contract::{
    ClientQuestions, ComparedAmounts, EmissionCheck, ExpectedNoteIdentity, NoteDoubt, PreviewLine, PrintableSource,
    ProviderTexts, SettingsIssue, SplitAuthor, StateText,
};
use super::errors::PlainRejection;
use super::fee_split::FeeSplit;
use super::fixed_iss::{FixedIssLesson, LotAnswer};
use super::national_fields::NationalFields;
use super::note_answers::NoteQuestions;
use super::settings::{FirmNfseSettings, MunicipalTaxSettings};
use super::state_notes::CODE_NOTE_SEEN;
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
    /// Day of the service. `None` while a person still has to say it.
    pub service_date: Option<String>,
    pub document_series: String,
    pub document_number: i64,
    pub municipality_ibge: String,
    pub issuer_cnpj: String,
    pub municipal_registration: Option<String>,
    pub op_simp_nac: String,
    pub reg_esp_trib: String,
    pub taker: Option<TakerData>,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs: Option<IbsCbsClassification>,
    pub service_description: String,
    pub service_gross_cents: i64,
    pub iss_retained: bool,
    pub iss_rate_bps: Option<i32>,
    pub irrf_cents: i64,
    pub csll_cents: i64,
    /// PIS, COFINS and CSLL together, only on invoices from before the new rules.
    pub csrf_cents: i64,
    pub municipal_tax: MunicipalTaxSettings,
    pub national: NationalFields,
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
    ValidatedOnly {
        summary: String,
        raw_xml: String,
        /// The answer names a note although a validation creates none, so nobody may read "no note was created".
        names_a_note: bool,
        /// Codes of the alerts beside the validation.
        alerts: Vec<String>,
    },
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
    /// Identifier of the document being cancelled, as it was sent to the authority.
    pub dps_id: &'a str,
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
    pub dps_id: &'a str,
    pub access_key: Option<&'a str>,
    pub nfse_number: Option<&'a str>,
    pub issuer_cnpj: &'a str,
    pub issuer_im: Option<&'a str>,
    pub cert: &'a LoadedA1Certificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryCancellationOutcome {
    Cancelled {
        event_xml: String,
    },
    /// The note was cancelled because another one, which is valid, took its place.
    Replaced {
        event_xml: String,
        substitute_key: Option<String>,
    },
    NotFound,
}

/// Transport/network/ambiguous failure modes. Timeouts and ambiguous responses MUST put the note in `incerta` / `cancelando`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NfseTransportError {
    #[error("provider request timed out")]
    Timeout,
    #[error("ambiguous provider response: {0}")]
    Ambiguous(String),
    /// The authority answered with a code that does not settle whether the note exists. The code
    /// and message are stored for the user, and the document still goes to `incerta`.
    #[error("unclear provider reply {code}")]
    UnclearReply {
        code: String,
        message: String,
        /// Number of the note, when the authority named one (see `note_seen`).
        number: Option<String>,
    },
    /// Only for an emission: the provider stopped, for the reason inside, before it sent the document.
    /// ActaZ relies on it to say that nothing left, so it must never cover a failure while sending.
    #[error("stopped before sending: {0}")]
    NotSent(Box<Self>),
    #[error("provider transport configuration error: {0}")]
    Config(String),
}

impl NfseTransportError {
    /// The authority has a note for this request, but ActaZ could not read, choose or fetch it. No later
    /// answer takes this back.
    pub(super) fn note_seen(number: Option<String>, message: impl Into<String>) -> Self {
        Self::UnclearReply {
            code: CODE_NOTE_SEEN.to_owned(),
            message: message.into(),
            number,
        }
    }

    /// Code and message, when the authority answered with one that settles nothing.
    pub(super) fn unclear_reply(&self) -> Option<(&str, &str)> {
        match self {
            Self::UnclearReply { code, message, .. } => Some((code, message)),
            _ => None,
        }
    }

    /// Number, if known, and message of a note the authority showed.
    pub(super) fn seen_note(&self) -> Option<(Option<&str>, &str)> {
        match self {
            Self::UnclearReply { code, message, number } if code == CODE_NOTE_SEEN => {
                Some((number.as_deref(), message))
            }
            _ => None,
        }
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Provider abstraction for Brazilian NFS-e tax authorities (`SefinNacionalProvider`, `SaoPauloNfseProvider`, `FakeNfseProvider`).
///
/// No method has a default body: each authority must state its own answer (see `contract`).
pub trait NfseProvider: Send + Sync {
    fn code(&self) -> &'static str;

    fn test_mode_capability(&self) -> TestModeCapability;

    /// Wording for the shared document states.
    fn texts(&self) -> &'static ProviderTexts;

    /// Wording for a lookup that did not find the document, and what sending it again would do.
    fn not_found_text(&self, environment: NfseEnvironment) -> StateText;

    /// Refuses values this authority cannot accept when an administrator saves the settings.
    fn settings_issues(&self, settings: &FirmNfseSettings) -> Vec<SettingsIssue>;

    /// Everything that blocks this emission at this authority, in pt-BR. Runs in the preview and
    /// again, under lock, before a number is claimed.
    fn emission_issues(&self, check: &EmissionCheck<'_>) -> Vec<String>;

    /// Values the provider computes or sends on its own and a human must see before confirming.
    fn preview_lines(&self, check: &EmissionCheck<'_>) -> Vec<PreviewLine>;

    /// The agreed fee as service value, CBS and IBS. `None` when an answer is missing.
    fn fee_split(&self, check: &EmissionCheck<'_>) -> Option<FeeSplit>;
    /// Who divides the fee on the note, which decides its total and what the preview may promise.
    fn split_author(&self) -> SplitAuthor;

    /// What this authority needs to know about the client for this note, so the preview offers a form for it.
    fn client_questions(&self, check: &EmissionCheck<'_>) -> ClientQuestions;

    /// What a person has to answer for this one note, and what they must know before they confirm it.
    fn note_questions(&self, check: &EmissionCheck<'_>) -> NoteQuestions;

    /// What the answer to `signed_request` says about the rate of a firm with a fixed ISS. `None` when the request is not
    /// one of the firm as `settings` describe it now, or when this authority documents how to write the rate.
    fn fixed_iss_lesson(
        &self,
        signed_request: &str,
        settings: &FirmNfseSettings,
        answer: &LotAnswer,
    ) -> Option<FixedIssLesson>;

    /// `true` for refusal codes meaning the identifier already exists at the authority: the
    /// document must go to `incerta` and be looked up, never receive a new number (B1).
    fn is_duplicate_rejection_code(&self, code: &str) -> bool;

    fn explain_rejection(&self, code: &str, raw_message: &str) -> PlainRejection;

    /// Accepts a note only when its XML matches our own request.
    fn verify_authorized_note(
        &self,
        note: &AuthorizedNote,
        expected: &ExpectedNoteIdentity<'_>,
    ) -> Result<(), NoteDoubt>;

    /// Fiscal issue date (`YYYY-MM-DD`) as written in the note, never invented.
    fn issued_on_date_from_xml(&self, xml: &str) -> Option<String>;

    /// The amounts of an authorized note that are compared with the ones ActaZ announced.
    fn compared_amounts(&self, xml: &str) -> ComparedAmounts;

    /// Printable document for the client, read from the stored note.
    fn printable_document(&self, source: &PrintableSource<'_>) -> Result<Document, String>;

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
