//! What every tax authority must answer for itself, so the shared issuance code never names one
//! (#439, ADR 0086).
//!
//! `NfseProvider` has no default bodies for these answers: a national default would be inherited in
//! silence by the next city, whose rules on duplicates, dates, and wording are different.

use serde::Serialize;

use super::settings::FirmNfseSettings;
use super::xml::TakerData;

/// Expected identity stored on `nfse_documents` at claim time to validate any recovered note (B1).
#[derive(Clone, Copy)]
pub struct ExpectedNoteIdentity<'a> {
    pub dps_id: &'a str,
    pub issuer_cnpj: &'a str,
    pub taker_document_digits: Option<&'a str>,
    pub service_gross_cents: i64,
    /// The exact signed request ActaZ stored before sending. A provider whose identifier can be
    /// reused by another system compares the note against it as well.
    pub signed_request_xml: Option<&'a str>,
}

/// Everything a provider needs to refuse an emission before any number is claimed.
#[derive(Clone, Copy)]
pub struct EmissionCheck<'a> {
    pub settings: &'a FirmNfseSettings,
    pub taker: Option<&'a TakerData>,
    /// Competence of the invoice (`YYYY-MM-DD`).
    pub competence_date: &'a str,
    /// Today in São Paulo time (`YYYY-MM-DD`).
    pub issue_date: &'a str,
    pub public_body_payer: bool,
    pub service_description: &'a str,
    pub service_gross_cents: i64,
    /// `true` when the stored signed request of a `nao_localizada` attempt is sent again unchanged,
    /// so rules about today's date do not apply to it.
    pub resends_stored_request: bool,
}

/// One extra line a provider adds to the human preview (values it computes or sends on its own).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreviewLine {
    pub label: String,
    pub value: String,
}

/// One refused settings field, with its pt-BR message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsIssue {
    pub field: &'static str,
    pub message: String,
}

/// pt-BR message and next step stored with a document state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateText {
    pub message: &'static str,
    pub guidance: &'static str,
}

/// Provider wording for shared state transitions. The states are the same for every provider; what
/// they mean at the authority is not (São Paulo may replace a repeated RPS, the national system refuses it).
#[derive(Clone, Copy, Debug)]
pub struct ProviderTexts {
    pub duplicate_document: &'static str,
    pub missing_issue_date: StateText,
    pub missing_issue_date_on_repair: &'static str,
    pub identity_conflict_guidance: &'static str,
    pub conflict_closed_guidance: &'static str,
    pub stored_note_is_ours: &'static str,
    pub cancellation_not_found: StateText,
    pub resend_after_change_refused: &'static str,
}

/// Stored note and names used to build the printable document.
#[derive(Clone, Copy)]
pub struct PrintableSource<'a> {
    pub xml: &'a str,
    pub environment: &'a str,
    pub status: &'a str,
    pub document_id: &'a str,
    pub access_key: Option<&'a str>,
    pub nfse_number: Option<&'a str>,
    pub issued_at: Option<&'a str>,
    pub fallback_issuer_name: &'a str,
    pub fallback_taker_name: &'a str,
}
