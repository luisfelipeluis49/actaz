//! Fixed-width texts signed inside each RPS and each cancellation (manual v3.4.2, pp. 55-57 and 72-73).

use crate::services::nfse::provider::NfseTransportError;

/// Client document kinds of the RPS signature (p. 56).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakerKind {
    Cpf,
    Cnpj,
}

impl TakerKind {
    const fn code(self) -> char {
        match self {
            Self::Cpf => '1',
            Self::Cnpj => '2',
        }
    }
}

/// Values of one RPS in the order they are signed. Every RPS from ActaZ has status `N` (normal).
#[derive(Clone, Debug)]
pub struct RpsSignatureFields<'a> {
    pub registration: u64,
    pub series: &'a str,
    pub number: u64,
    /// `YYYY-MM-DD`.
    pub issue_date: &'a str,
    pub taxation: char,
    pub iss_retained: bool,
    pub amount_cents: i64,
    pub deductions_cents: i64,
    pub service_code: &'a str,
    pub taker_kind: TakerKind,
    pub taker_document: &'a str,
}

const RPS_TEXT_LEN: usize = 90;
const CANCELLATION_TEXT_LEN: usize = 20;

/// Builds the 90-character text of an RPS without an intermediary. A value wider than its column is
/// refused, because a cut value would sign a different note.
pub fn rps_signature_text(fields: &RpsSignatureFields<'_>) -> Result<String, NfseTransportError> {
    let date: String = fields.issue_date.chars().filter(|c| *c != '-').collect();
    let text = format!(
        "{:0>12}{:<5}{:0>12}{date}{}N{}{:0>15}{:0>15}{:0>5}{}{:0>14}",
        fields.registration,
        fields.series,
        fields.number,
        fields.taxation,
        if fields.iss_retained { 'S' } else { 'N' },
        fields.amount_cents,
        fields.deductions_cents,
        fields.service_code,
        fields.taker_kind.code(),
        fields.taker_document,
    );
    exact_ascii(text, RPS_TEXT_LEN)
}

/// Builds the 20-character text of a cancellation: CCM (8) + note number (12).
pub fn cancellation_signature_text(registration: u64, note_number: u64) -> Result<String, NfseTransportError> {
    exact_ascii(format!("{registration:0>8}{note_number:0>12}"), CANCELLATION_TEXT_LEN)
}

fn exact_ascii(text: String, len: usize) -> Result<String, NfseTransportError> {
    if text.is_ascii() && text.len() == len {
        return Ok(text);
    }
    Err(NfseTransportError::Config(
        "a value does not fit the São Paulo signature layout".to_owned(),
    ))
}
