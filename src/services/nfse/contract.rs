//! What every tax authority must answer for itself, so the shared issuance code never names one
//! (#439, ADR 0086).
//!
//! `NfseProvider` has no default bodies for these answers: a national default would be inherited in
//! silence by the next city, whose rules on duplicates, dates, and wording are different.

use serde::Serialize;

use super::fee_split::FeeSplit;
use super::fixed_iss::FixedIssForm;
use super::national_fields::GovernmentPurchase;
use super::settings::FirmNfseSettings;
use super::tax_start::TaxStart;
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
    /// First day of the new rules.
    pub start: TaxStart,
    pub service_description: &'a str,
    pub service_gross_cents: i64,
    pub withheld: WithheldTaxes,
    /// The firm pays ISS per professional, so none belongs to this fee.
    pub fixed_iss: bool,
    /// Chosen when a person confirms the note; `None` in the preview.
    pub purchase: Option<&'a GovernmentPurchase>,
    /// Day of the service as a person typed it (`NoteAnswers`).
    pub service_date: Option<&'a str>,
    /// Chosen by a person for this note (`NoteAnswers`).
    pub fixed_iss_form: Option<FixedIssForm>,
    /// `true` when the stored signed request of a `nao_localizada` attempt is sent again unchanged,
    /// so rules about today's date do not apply to it.
    pub resends_stored_request: bool,
}

/// Taxes the client withholds from the fee, as the invoice records them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WithheldTaxes {
    pub iss_cents: i64,
    pub irrf_cents: i64,
    pub csll_cents: i64,
    /// PIS, COFINS and CSLL together, only on invoices from before the new rules.
    pub csrf_cents: i64,
}

/// What the screen must ask about the client for this note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClientQuestions {
    pub address: bool,
    pub personal_use: bool,
    /// Whether the client is a public-law body, and of which government.
    pub public_body: bool,
    /// How payment and service relate in a sale to a public-law body. Asked for each note, never stored.
    pub purchase: bool,
}

impl ClientQuestions {
    pub(super) const fn about_client(self) -> bool {
        self.address || self.personal_use || self.public_body
    }
}

/// Who divides the fee into service value, CBS and IBS on the note itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAuthor {
    /// The request states the service value of ActaZ's split, so the note has the total of the split.
    ActaZ,
    /// The request states only the fee, and the authority divides it with its own method.
    Authority,
}

impl SplitAuthor {
    /// Total that the note will have.
    pub(super) const fn note_total_cents(self, split: &FeeSplit) -> i64 {
        match self {
            Self::ActaZ => split.total_cents(),
            Self::Authority => split.fee_cents,
        }
    }
}

/// What an authorized note says in cents, where the authority calculates it and can arrive at another value than ActaZ.
/// `None` for a value that needs no comparison or cannot be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComparedAmounts {
    /// Service value, CBS and IBS.
    pub total: Option<i64>,
    pub iss: Option<i64>,
}

/// Why a note that the authority returned is not simply taken as ours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteDoubt {
    /// A value of the note is another one, or the note is not valid. An administrator may confirm that it is not ours,
    /// and a new note can follow.
    NotOurs(String),
    /// Nothing contradicts our request, but a value that must be compared is absent or unreadable. The note can be ours,
    /// so nothing may be issued beside it.
    Unclear(String),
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
    /// Fee net of the invoice, when known, to note any 1–2 cent rounding difference on the printed note.
    pub invoice_net_cents: Option<i64>,
}
