//! One note as the city returns it (`tpNFe`), and the check that it is ours.

use laravel::time::Timestamp;
use roxmltree::{Document, Node};

use crate::services::nfse::contract::ExpectedNoteIdentity;
use crate::services::nfse::note_verify::{extract_iso_date_prefix, parse_decimal_cents};
use crate::services::nfse::provider::{AuthorizedNote, NfseTransportError};

use super::note_xml::standalone_xml;
use super::replies::{child_text, children, note_seen, read_rps_key};
use super::rps_key::{RpsKey, parse_registration};

/// The city writes dates without a time zone, in local time. Brazil has had no daylight saving time since 2019.
const CITY_UTC_OFFSET: &str = "-03:00";
const NATIONAL_KEY_LEN: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoteStatus {
    Normal,
    Cancelled,
    /// `E`, "extraviada".
    Lost,
}

#[derive(Clone, Debug)]
pub(super) struct CityNote {
    pub xml: String,
    pub registration: u64,
    pub number: u64,
    pub status: NoteStatus,
    pub rps: Option<RpsKey>,
    national_key: Option<String>,
    issued_at: String,
    charged_cents: Option<i64>,
    rps_date: Option<String>,
}

impl CityNote {
    /// `None` when the note lacks what identifies it.
    pub(super) fn from_node(node: Node<'_, '_>, source: &str) -> Option<Self> {
        let key = children(node, "ChaveNFe").next()?;
        Some(Self {
            xml: standalone_xml(node, source)?,
            registration: parse_registration(child_text(key, "InscricaoPrestador")?)?,
            number: child_text(key, "NumeroNFe")?.parse().ok()?,
            status: parse_status(child_text(node, "StatusNFe")?)?,
            rps: children(node, "ChaveRPS").next().and_then(read_rps_key),
            national_key: child_text(key, "ChaveNotaNacional")
                .filter(|value| value.len() == NATIONAL_KEY_LEN && value.is_ascii())
                .map(str::to_owned),
            issued_at: child_text(node, "DataEmissaoNFe").unwrap_or_default().to_owned(),
            charged_cents: charged_cents(node),
            rps_date: child_text(node, "DataEmissaoRPS").and_then(city_date),
        })
    }

    /// A note without a value that `verify` compares, or without its own date, is unclear: it can be looked up again.
    /// Calling it another note would let an administrator confirm "not ours" and issue a second one.
    pub(super) fn into_authorized(self) -> Result<AuthorizedNote, NfseTransportError> {
        let unreadable = |what: &str| {
            let message = format!(
                "A prefeitura localizou a nota nº {}, mas {what} veio ausente ou ilegível.",
                self.number
            );
            Err(note_seen(Some(self.number), &message))
        };
        let (Some(issued_at), Some(issued_on)) = (
            parse_city_datetime(&self.issued_at),
            extract_iso_date_prefix(&self.issued_at),
        ) else {
            return unreadable("a data de emissão");
        };
        if self.charged_cents.is_none() {
            return unreadable("o valor");
        }
        if self.rps_date.is_none() {
            return unreadable("a data do RPS");
        }
        Ok(AuthorizedNote {
            access_key: self.national_key,
            nfse_number: Some(self.number.to_string()),
            issued_at: Some(issued_at),
            issued_on_date: Some(issued_on),
            xml: self.xml,
        })
    }
}

fn parse_status(raw: &str) -> Option<NoteStatus> {
    match raw {
        "N" => Some(NoteStatus::Normal),
        "C" => Some(NoteStatus::Cancelled),
        "E" => Some(NoteStatus::Lost),
        _ => None,
    }
}

fn parse_city_datetime(raw: &str) -> Option<Timestamp> {
    raw.parse()
        .ok()
        .or_else(|| format!("{raw}{CITY_UTC_OFFSET}").parse().ok())
}

/// The day of an `xs:date`, which may carry a time or a time zone after it.
fn city_date(raw: &str) -> Option<String> {
    let zone_follows = matches!(raw.as_bytes().get(10), Some(b'Z' | b'+' | b'-'));
    extract_iso_date_prefix(if zone_follows { raw.get(..10)? } else { raw })
}

pub(super) fn issued_on_date(xml: &str) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    child_text(doc.root_element(), "DataEmissaoNFe").and_then(extract_iso_date_prefix)
}

/// Accepts a note only when it is valid at the city and matches our stored request: RPS key, provider,
/// client, amount, and RPS date. The date matters because the same client often has the same monthly fee,
/// and another system may have used the same series.
pub(super) fn verify(note_xml: &str, expected: &ExpectedNoteIdentity<'_>) -> Result<(), String> {
    let doc = Document::parse(note_xml).map_err(|_| mismatch("o XML da nota está ilegível"))?;
    let root = doc.root_element();
    let note = CityNote::from_node(root, note_xml).ok_or_else(|| mismatch("a nota veio sem identificação"))?;
    let key = RpsKey::from_document_id(expected.dps_id).map_err(|_| mismatch("o RPS desta fatura é inválido"))?;
    if note.rps.as_ref() != Some(&key) || note.registration != key.registration() {
        return Err(mismatch("o RPS é outro"));
    }
    if party_document(root, "CPFCNPJPrestador") != Some(expected.issuer_cnpj) {
        return Err(mismatch("o prestador é outro"));
    }
    let taker = party_document(root, "CPFCNPJTomador");
    if taker.is_none() || taker != expected.taker_document_digits {
        return Err(mismatch("o CPF ou CNPJ do cliente é outro"));
    }
    if note.charged_cents != Some(expected.service_gross_cents) {
        return Err(mismatch("o valor é outro"));
    }
    let requested_on = expected.signed_request_xml.and_then(request_issue_date);
    if requested_on.is_none() || note.rps_date != requested_on {
        return Err(mismatch("a data do RPS é outra"));
    }
    match note.status {
        NoteStatus::Normal => Ok(()),
        NoteStatus::Cancelled => Err(not_valid(note.number, "cancelada")),
        NoteStatus::Lost => Err(not_valid(note.number, "extraviada")),
    }
}

/// CPF or CNPJ of one party. The city also returns an empty `NIF` beside the CNPJ.
pub(super) fn party_document<'a>(note: Node<'a, '_>, party: &str) -> Option<&'a str> {
    let node = children(note, party).next()?;
    child_text(node, "CNPJ").or_else(|| child_text(node, "CPF"))
}

/// Amount charged to the client. `ValorServicos` is the mandatory field of the layout and is used only
/// when the final amount is absent.
pub(super) fn charged_cents(note: Node<'_, '_>) -> Option<i64> {
    child_text(note, "ValorFinalCobrado")
        .or_else(|| child_text(note, "ValorServicos"))
        .and_then(parse_decimal_cents)
}

/// Date of the single RPS in our own signed request.
fn request_issue_date(signed_request: &str) -> Option<String> {
    let doc = Document::parse(signed_request).ok()?;
    let rps = children(doc.root_element(), "RPS").next()?;
    child_text(rps, "DataEmissao").and_then(city_date)
}

fn mismatch(detail: &str) -> String {
    format!(
        "A nota encontrada na prefeitura não corresponde a esta fatura ({detail}). Outro sistema pode ter usado a mesma série e o mesmo número de RPS."
    )
}

fn not_valid(number: u64, status: &str) -> String {
    format!("A nota nº {number} deste RPS está {status} na prefeitura, portanto não vale para esta fatura.")
}
