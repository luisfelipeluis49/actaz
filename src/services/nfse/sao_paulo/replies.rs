//! Reading of the city's replies. A reply that does not settle the question is an error, never
//! "refused", "accepted" or "not found".

use roxmltree::{Document, Node};

use crate::services::nfse::provider::NfseTransportError;
use crate::services::nfse::tax_id_mask::hide_tax_ids;

use super::note::{CityNote, NoteStatus};
use super::refusals::{RATE_REFUSED, is_cancellation_refusal, is_issue_refusal};
use super::rps_key::RpsKey;

const NOTE_NOT_FOUND: &str = "1106";
const UNREADABLE_NOTE: &str = "A prefeitura localizou uma nota, mas o ActaZ não conseguiu ler a resposta.";
/// The city cancelled the note of an earlier sending of the same RPS and issued another one.
const EARLIER_NOTE_REPLACED: &str = "217";
const MAX_CODE_CHARS: usize = 16;
const MAX_TEXT_CHARS: usize = 500;

/// One `Alerta` or `Erro` (`tpEvento`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CityEvent {
    pub code: String,
    pub text: String,
}

struct Header {
    success: bool,
    alerts: Vec<CityEvent>,
    errors: Vec<CityEvent>,
}

/// What a lot reply settles.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LotOutcome {
    /// The city created this note number for our RPS.
    Issued(u64),
    Refused(CityEvent),
}

pub(super) struct LotReply {
    header: Header,
    issued: Vec<(RpsKey, u64)>,
    pub(super) raw_xml: String,
}

pub(super) struct LookupReply {
    header: Header,
    notes: Vec<CityNote>,
}

pub(super) struct CancellationReply {
    header: Header,
}

impl LotReply {
    pub(super) fn parse(raw_xml: String) -> Result<Self, NfseTransportError> {
        let doc = parse_document(&raw_xml, "RetornoEnvioLoteRPS")?;
        let header = Header::read(doc.root_element())?;
        let issued = children(doc.root_element(), "ChaveNFeRPS")
            .map(|node| read_issued(node).ok_or_else(|| unreadable("has an unreadable note key")))
            .collect::<Result<Vec<_>, _>>()?;
        drop(doc);
        Ok(Self {
            header,
            issued,
            raw_xml,
        })
    }

    /// Result of the test operation: the alerts when the lot is valid, or the refusal.
    pub(super) fn settle_validation(&self) -> Result<Result<Vec<CityEvent>, CityEvent>, NfseTransportError> {
        if let Some(refusal) = self.header.refusal(is_issue_refusal) {
            if self.issued.is_empty() {
                return Ok(Err(refusal));
            }
            return Err(self.named_note("A prefeitura recusou o lote de teste, mas a resposta cita uma nota."));
        }
        if self.header.success && self.header.errors.is_empty() {
            return Ok(Ok(self.header.alerts.clone()));
        }
        Err(self.header.unclear("A prefeitura não confirmou a validação do lote."))
    }

    pub(super) fn note_numbers(&self) -> Vec<String> {
        self.issued.iter().map(|(_, number)| number.to_string()).collect()
    }

    pub(super) fn settle_issue(&self, key: &RpsKey) -> Result<LotOutcome, NfseTransportError> {
        if let Some(refusal) = self.header.refusal(is_issue_refusal)
            && self.issued.is_empty()
        {
            return Ok(LotOutcome::Refused(refusal));
        }
        let replaced = self.header.alerts.iter().find(|a| a.code == EARLIER_NOTE_REPLACED);
        let settled = self.header.success && self.header.errors.is_empty() && replaced.is_none();
        match (self.issued.as_slice(), replaced) {
            ([(issued_key, number)], _) if settled && issued_key == key => Ok(LotOutcome::Issued(*number)),
            ([], None) => Err(self
                .header
                .unclear("A prefeitura não confirmou se emitiu a nota deste RPS.")),
            (_, Some(alert)) => Err(self.named_note(&format!(
                "A prefeitura avisou que substituiu uma nota anterior deste RPS (alerta {}): {}",
                alert.code, alert.text
            ))),
            _ => Err(self.named_note(
                "A prefeitura informou uma nota na resposta ao envio, mas não confirmou que ela é deste RPS.",
            )),
        }
    }

    /// The answer is not a clear "issued", yet it speaks of a note, so a note exists.
    fn named_note(&self, message: &str) -> NfseTransportError {
        let number = match self.issued.as_slice() {
            [(_, number)] => Some(*number),
            _ => None,
        };
        note_seen(number, message)
    }
}

impl LookupReply {
    pub(super) fn parse(xml: &str) -> Result<Self, NfseTransportError> {
        let doc = parse_document(xml, "RetornoConsulta")?;
        let header = Header::read(doc.root_element())?;
        let notes = children(doc.root_element(), "NFe")
            .map(|node| CityNote::from_node(node, xml).ok_or_else(|| note_seen(None, UNREADABLE_NOTE)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { header, notes })
    }

    /// Notes of the reply; empty only when the city says that the note does not exist.
    fn settled_notes(self) -> Result<Vec<CityNote>, NfseTransportError> {
        let Self { header, notes } = self;
        let only_not_found = !header.errors.is_empty() && header.errors.iter().all(|e| e.code == NOTE_NOT_FOUND);
        match (notes.is_empty(), header.success) {
            (true, false) if only_not_found => Ok(notes),
            (false, true) if header.errors.is_empty() => Ok(notes),
            (false, _) => Err(note_seen(None, UNREADABLE_NOTE)),
            _ => Err(header.unclear("A prefeitura respondeu à consulta sem dizer se a nota existe.")),
        }
    }

    /// The note of our RPS. A resent RPS can leave cancelled notes behind the valid one. When only
    /// cancelled ones exist the latest is returned, because "not found" would allow a second sending.
    pub(super) fn settle_by_rps(self, key: &RpsKey) -> Result<Option<CityNote>, NfseTransportError> {
        let mut notes = self.settled_notes()?;
        if notes.iter().any(|note| note.rps.as_ref() != Some(key)) {
            // It may be ours after all: the city could write the series in another format.
            return Err(note_seen(
                None,
                "A prefeitura respondeu à consulta com a nota de outro RPS.",
            ));
        }
        notes.sort_by_key(|note| note.number);
        let live = notes.iter().filter(|note| note.status == NoteStatus::Normal).count();
        if live > 1 {
            return Err(note_seen(
                None,
                "A prefeitura tem mais de uma nota válida para este RPS.",
            ));
        }
        let position = notes
            .iter()
            .position(|note| note.status == NoteStatus::Normal)
            .or_else(|| notes.len().checked_sub(1));
        Ok(position.map(|index| notes.swap_remove(index)))
    }

    /// The note with this number. "Not found" is unclear here: the note was authorized before.
    pub(super) fn settle_by_number(self, registration: u64, number: u64) -> Result<CityNote, NfseTransportError> {
        let mut notes = self.settled_notes()?;
        match (notes.pop(), notes.is_empty()) {
            (Some(note), true) if note.number == number && note.registration == registration => Ok(note),
            _ => Err(unclear("A prefeitura não localizou esta nota pelo número.")),
        }
    }
}

impl CancellationReply {
    pub(super) fn parse(xml: &str) -> Result<Self, NfseTransportError> {
        let doc = parse_document(xml, "RetornoCancelamentoNFe")?;
        Ok(Self {
            header: Header::read(doc.root_element())?,
        })
    }

    /// `Ok(None)` when the city accepted the request.
    pub(super) fn settle(&self) -> Result<Option<CityEvent>, NfseTransportError> {
        if let Some(refusal) = self.header.refusal(is_cancellation_refusal) {
            return Ok(Some(refusal));
        }
        if self.header.success && self.header.errors.is_empty() {
            return Ok(None);
        }
        Err(self.header.unclear("A prefeitura não confirmou o cancelamento."))
    }
}

impl Header {
    fn read(root: Node<'_, '_>) -> Result<Self, NfseTransportError> {
        let success = children(root, "Cabecalho")
            .next()
            .and_then(|header| child_text(header, "Sucesso"))
            .and_then(parse_bool)
            .ok_or_else(|| unreadable("does not say whether it succeeded"))?;
        Ok(Self {
            success,
            alerts: read_events(root, "Alerta")?,
            errors: read_events(root, "Erro")?,
        })
    }

    /// A refusal needs a clear "no" and only codes known to mean that nothing was created. The rate comes first among
    /// several: a firm with a fixed ISS learns from it how to write its rate.
    fn refusal(&self, is_refusal: fn(&str) -> bool) -> Option<CityEvent> {
        let refused = !self.success && self.errors.iter().all(|error| is_refusal(&error.code));
        let rate = self.errors.iter().find(|error| error.code == RATE_REFUSED);
        let main = rate.or(self.errors.first()).filter(|_| refused)?;
        let text = self
            .errors
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        Some(CityEvent {
            code: main.code.clone(),
            text: cut(&text),
        })
    }

    fn unclear(&self, fallback: &str) -> NfseTransportError {
        match self.errors.first() {
            Some(error) => error.as_unclear(),
            None => unclear(fallback),
        }
    }
}

impl CityEvent {
    fn as_unclear(&self) -> NfseTransportError {
        unclear_with(&self.code, &self.text)
    }
}

pub(super) fn unclear(message: &str) -> NfseTransportError {
    unclear_with("SEM_CONFIRMACAO", message)
}

/// The city answered with a note, but it could not be read, chosen or matched to this RPS.
pub(super) fn note_seen(number: Option<u64>, message: &str) -> NfseTransportError {
    NfseTransportError::note_seen(number.map(|number| number.to_string()), message)
}

fn unclear_with(code: &str, message: &str) -> NfseTransportError {
    NfseTransportError::UnclearReply {
        code: code.to_owned(),
        message: message.to_owned(),
        number: None,
    }
}

fn unreadable(what: &str) -> NfseTransportError {
    NfseTransportError::Ambiguous(format!("city reply {what}"))
}

fn parse_document<'a>(xml: &'a str, root: &str) -> Result<Document<'a>, NfseTransportError> {
    let doc = Document::parse(xml).map_err(|_| unreadable("is not XML"))?;
    if doc.root_element().tag_name().name() != root {
        return Err(unreadable("has another root element"));
    }
    Ok(doc)
}

fn read_events(root: Node<'_, '_>, tag: &str) -> Result<Vec<CityEvent>, NfseTransportError> {
    children(root, tag)
        .map(|node| {
            let code = child_text(node, "Codigo").ok_or_else(|| unreadable("has an event without a code"))?;
            Ok(CityEvent {
                code: code.chars().take(MAX_CODE_CHARS).collect(),
                text: hide_tax_ids(
                    child_text(node, "Descricao").unwrap_or("Sem descrição da prefeitura."),
                    MAX_TEXT_CHARS,
                ),
            })
        })
        .collect()
}

fn read_issued(node: Node<'_, '_>) -> Option<(RpsKey, u64)> {
    let note = children(node, "ChaveNFe").next()?;
    let rps = read_rps_key(children(node, "ChaveRPS").next()?)?;
    Some((rps, child_text(note, "NumeroNFe")?.parse().ok()?))
}

pub(super) fn read_rps_key(node: Node<'_, '_>) -> Option<RpsKey> {
    RpsKey::from_reply(
        child_text(node, "InscricaoPrestador")?,
        child_text(node, "SerieRPS")?,
        child_text(node, "NumeroRPS")?,
    )
}

pub(super) fn children<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> impl Iterator<Item = Node<'a, 'input>> + use<'a, 'input> {
    let name = name.to_owned();
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

pub(super) fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    children(node, name)
        .next()
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}
