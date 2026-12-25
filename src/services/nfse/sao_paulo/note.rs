//! One note as the city returns it (`tpNFe`), and the check that it is ours.

use laravel::time::Timestamp;
use roxmltree::{Document, Node};

use crate::services::nfse::contract::{ExpectedNoteIdentity, NoteDoubt};
use crate::services::nfse::note_verify::{extract_iso_date_prefix, parse_decimal_cents};
use crate::services::nfse::provider::AuthorizedNote;

use super::note_xml::standalone_xml;
use super::replies::{child_text, children, read_rps_key};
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
            rps_date: child_text(node, "DataEmissaoRPS").and_then(city_date),
        })
    }

    /// `verify` decides whether it is ours. A date that ActaZ cannot read stays empty and is never invented.
    pub(super) fn into_authorized(self) -> AuthorizedNote {
        AuthorizedNote {
            access_key: self.national_key,
            nfse_number: Some(self.number.to_string()),
            issued_at: parse_city_datetime(&self.issued_at),
            issued_on_date: extract_iso_date_prefix(&self.issued_at),
            xml: self.xml,
        }
    }

    fn has_its_own_date(&self) -> bool {
        parse_city_datetime(&self.issued_at).is_some() && extract_iso_date_prefix(&self.issued_at).is_some()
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

/// The ISS as the city calculated it.
pub(super) fn iss_cents(xml: &str) -> Option<i64> {
    let doc = Document::parse(xml).ok()?;
    child_text(doc.root_element(), "ValorISS").and_then(parse_decimal_cents)
}

/// Accepts a note only when it is valid at the city and matches our stored request: RPS key, provider,
/// client, amount, and RPS date. The date matters because the same client often has the same monthly fee,
/// and another system may have used the same series.
///
/// One value that differs is enough to call the note another one. An absent or unreadable value never is: that would let
/// an administrator confirm "not ours" and issue a second note.
pub(super) fn verify(note_xml: &str, expected: &ExpectedNoteIdentity<'_>) -> Result<(), NoteDoubt> {
    let doc = Document::parse(note_xml).map_err(|_| unclear("o XML da nota está ilegível"))?;
    let root = doc.root_element();
    let note = CityNote::from_node(root, note_xml).ok_or_else(|| unclear("a nota veio sem identificação"))?;
    let key = RpsKey::from_document_id(expected.dps_id).map_err(|_| unclear("o RPS desta fatura é inválido"))?;
    let compared = compare(root, &note, &key, expected);
    if let Some(value) = compared.iter().find(|value| value.same == Some(false)) {
        return Err(mismatch(value.another));
    }
    match note.status {
        NoteStatus::Normal => {}
        NoteStatus::Cancelled => return Err(not_valid(note.number, "cancelada")),
        NoteStatus::Lost => return Err(not_valid(note.number, "extraviada")),
    }
    if let Some(value) = compared.iter().find(|value| value.same.is_none()) {
        return Err(not_comparable(note.number, value.name));
    }
    if !note.has_its_own_date() {
        return Err(not_comparable(note.number, "a data de emissão"));
    }
    Ok(())
}

/// One value of the note beside the one of our request.
struct Compared {
    /// `None` when one of the two is absent or unreadable.
    same: Option<bool>,
    name: &'static str,
    another: &'static str,
}

fn compare(root: Node<'_, '_>, note: &CityNote, key: &RpsKey, expected: &ExpectedNoteIdentity<'_>) -> [Compared; 6] {
    let value = |same, name, another| Compared { same, name, another };
    let issuer = party_document(root, "CPFCNPJPrestador");
    let taker = party_document(root, "CPFCNPJTomador");
    let taker_is = same(taker, expected.taker_document_digits);
    let requested_on = expected.signed_request_xml.and_then(request_issue_date);
    let day_is = same(note.rps_date.as_ref(), requested_on.as_ref());
    let amount_is = same_amount(root, expected.service_gross_cents);
    [
        value(same(note.rps.as_ref(), Some(key)), "o RPS", "o RPS é outro"),
        value(Some(note.registration == key.registration()), "o RPS", "o RPS é outro"),
        value(
            same(issuer, Some(expected.issuer_cnpj)),
            "o CNPJ do prestador",
            "o prestador é outro",
        ),
        value(taker_is, "o CPF ou CNPJ do cliente", "o CPF ou CNPJ do cliente é outro"),
        value(amount_is, "o valor cobrado", "o valor é outro"),
        value(day_is, "a data do RPS", "a data do RPS é outra"),
    ]
}

/// `None` when one of the two is absent or unreadable.
fn same<T: PartialEq>(found: Option<T>, expected: Option<T>) -> Option<bool> {
    Some(found? == expected?)
}

/// Whether the note charges the fee. `ValorServicos` can be the value without CBS and IBS, so without the final amount
/// it can confirm the fee but not contradict it.
fn same_amount(note: Node<'_, '_>, fee_cents: i64) -> Option<bool> {
    let is_fee = |raw: &str| parse_decimal_cents(raw).map(|cents| cents == fee_cents);
    match child_text(note, "ValorFinalCobrado") {
        Some(raw) => is_fee(raw),
        None => child_text(note, "ValorServicos")
            .and_then(is_fee)
            .filter(|is_fee| *is_fee),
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

fn mismatch(detail: &str) -> NoteDoubt {
    NoteDoubt::NotOurs(format!(
        "A nota encontrada na prefeitura não corresponde a esta fatura ({detail}). Outro sistema pode ter usado a mesma série e o mesmo número de RPS."
    ))
}

fn not_valid(number: u64, status: &str) -> NoteDoubt {
    NoteDoubt::NotOurs(format!(
        "A nota nº {number} deste RPS está {status} na prefeitura, portanto não vale para esta fatura."
    ))
}

fn unclear(detail: &str) -> NoteDoubt {
    NoteDoubt::Unclear(format!(
        "A prefeitura localizou uma nota, mas o ActaZ não conseguiu compará-la com esta fatura ({detail})."
    ))
}

fn not_comparable(number: u64, what: &str) -> NoteDoubt {
    NoteDoubt::Unclear(format!(
        "A prefeitura localizou a nota nº {number}, mas {what} veio ausente ou ilegível."
    ))
}
