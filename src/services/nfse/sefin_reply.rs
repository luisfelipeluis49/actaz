//! Bounded reading and classification of Sefin Nacional JSON replies (#439, ADR 0086).

use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::national_rules::NATIONAL_TEXTS;
use super::note_verify::{extract_iso_date_prefix, extract_issue_moment_from_xml};
use super::provider::{
    AuthorizedNote, CancelNfseOutcome, EmitDpsOutcome, NfseTransportError, QueryCancellationOutcome, QueryDpsOutcome,
};
use super::wire::read_bounded_body;
use super::xml::gzip_base64_decode;

const ACCESS_KEY_CHARS: usize = 50;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Deserialize)]
struct SefinErrorItem {
    #[serde(alias = "Codigo", alias = "codigo")]
    codigo: Option<String>,
    #[serde(alias = "Descricao", alias = "descricao", alias = "Mensagem", alias = "mensagem")]
    descricao: Option<String>,
}

#[derive(Deserialize)]
struct SefinEmitResponse {
    #[serde(rename = "chaveAcesso")]
    chave_acesso: Option<String>,
    #[serde(rename = "nfseXmlGZipB64")]
    nfse_xml_gzip_b64: Option<String>,
    #[serde(
        alias = "Erros",
        alias = "erros",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    erros: Vec<SefinErrorItem>,
}

#[derive(Deserialize)]
pub(super) struct DpsLookupResponse {
    #[serde(rename = "chaveAcesso")]
    pub(super) chave_acesso: String,
}

#[derive(Deserialize)]
struct SefinEventResponse {
    #[serde(rename = "eventoXmlGZipB64")]
    evento_xml_gzip_b64: Option<String>,
    #[serde(
        alias = "Erros",
        alias = "erros",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    erros: Vec<SefinErrorItem>,
}

#[derive(Deserialize)]
struct SefinEventsListResponse {
    /// `None` when the answer has no list, which is not the same as an empty one.
    #[serde(alias = "Eventos")]
    eventos: Option<Vec<SefinEventEntry>>,
    #[serde(rename = "eventoXmlGZipB64")]
    evento_xml_gzip_b64: Option<String>,
}

#[derive(Deserialize)]
struct SefinEventEntry {
    #[serde(rename = "eventoXmlGZipB64", alias = "arquivoXml")]
    evento_xml_gzip_b64: Option<String>,
}

pub(super) async fn read_bounded_json<T: DeserializeOwned>(
    resp: reqwest::Response,
    label: &str,
) -> Result<T, NfseTransportError> {
    let buf = read_bounded_body(resp).await?;
    serde_json::from_slice(&buf).map_err(|_| NfseTransportError::Ambiguous(label.to_owned()))
}

/// Only HTTP 400/422 with explicit non-duplicate business errors count as a rejection.
/// Every non-business 4xx (401/403/408/409/429) or 5xx is `Ambiguous` -> `incerta` (B1). `E0014` (duplicate
/// DPS) and an access key without its document say that a note exists.
pub(super) async fn parse_emit_response(resp: reqwest::Response) -> Result<EmitDpsOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) && !matches!(status, 400 | 422) {
        return Err(NfseTransportError::Ambiguous(format!("HTTP {status}")));
    }
    let body: SefinEmitResponse = read_bounded_json(resp, &format!("non-JSON HTTP {status}")).await?;
    if (200..300).contains(&status)
        && let Some(key) = body.chave_acesso
    {
        let xml = body.nfse_xml_gzip_b64.and_then(|xml| gzip_base64_decode(&xml).ok());
        let note = xml.ok_or_else(|| note_without_document(&key))?;
        return Ok(EmitDpsOutcome::Authorized(build_authorized_note(key, note)));
    }
    if matches!(status, 400 | 422) && !body.erros.is_empty() {
        if has_duplicate_dps_error(&body.erros) {
            return Err(NfseTransportError::note_seen(None, NATIONAL_TEXTS.duplicate_document));
        }
        let (code, message) = first_error(&body.erros, status);
        return Ok(EmitDpsOutcome::Rejected { code, message });
    }
    Err(NfseTransportError::Ambiguous(format!("HTTP {status}")))
}

fn has_duplicate_dps_error(errors: &[SefinErrorItem]) -> bool {
    errors.iter().any(|item| {
        item.codigo
            .as_deref()
            .is_some_and(|c| c.trim().eq_ignore_ascii_case("E0014"))
    })
}

/// The authority named the access key of a note, so the note exists even though its document did not come.
pub(super) fn note_without_document(access_key: &str) -> NfseTransportError {
    let key: String = access_key.chars().take(ACCESS_KEY_CHARS).collect();
    let message =
        format!("O Emissor Nacional informou a nota com a chave de acesso {key}, mas ainda não devolveu o documento.");
    NfseTransportError::note_seen(None, message)
}

/// After `GET /dps/{id}` already returned a `chaveAcesso`, a `404` or any other failure on
/// `GET /nfse/{chave}` is a note without its document, NEVER `NotFound` (B1).
pub(super) async fn parse_lookup_nfse_response(
    resp: reqwest::Response,
    fallback_key: &str,
) -> Result<QueryDpsOutcome, NfseTransportError> {
    let missing = || note_without_document(fallback_key);
    if !resp.status().is_success() {
        return Err(missing());
    }
    let body = read_bounded_json::<SefinEmitResponse>(resp, "invalid NFS-e lookup JSON").await;
    let body = body.map_err(|_| missing())?;
    let xml = body.nfse_xml_gzip_b64.and_then(|xml| gzip_base64_decode(&xml).ok());
    let xml = xml.ok_or_else(missing)?;
    let key = body.chave_acesso.unwrap_or_else(|| fallback_key.to_owned());
    Ok(QueryDpsOutcome::Found(build_authorized_note(key, xml)))
}

pub(super) async fn parse_cancel_response(
    resp: reqwest::Response,
    expected_access_key: &str,
) -> Result<CancelNfseOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) && !matches!(status, 400 | 422) {
        return Err(NfseTransportError::Ambiguous(format!("HTTP {status}")));
    }
    let body: SefinEventResponse = read_bounded_json(resp, &format!("non-JSON HTTP {status}")).await?;
    if (200..300).contains(&status)
        && let Some(xml_b64) = body.evento_xml_gzip_b64
    {
        let event_xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
        if !is_confirmed_cancel_event_xml(&event_xml, expected_access_key)? {
            return Err(NfseTransportError::Ambiguous(
                "2xx cancel response XML does not confirm cancellation event e101101 for this NFS-e".to_owned(),
            ));
        }
        return Ok(CancelNfseOutcome::Cancelled { event_xml });
    }
    if matches!(status, 400 | 422) && !body.erros.is_empty() {
        let (code, message) = first_error(&body.erros, status);
        return Ok(CancelNfseOutcome::Rejected { code, message });
    }
    Err(NfseTransportError::Ambiguous(format!("HTTP {status}")))
}

pub(super) async fn parse_event_query_response(
    resp: reqwest::Response,
    expected_access_key: &str,
) -> Result<QueryCancellationOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if status == 404 {
        return Ok(QueryCancellationOutcome::NotFound);
    }
    if !(200..300).contains(&status) {
        return Err(NfseTransportError::Ambiguous(format!("HTTP {status}")));
    }
    let body: SefinEventsListResponse = read_bounded_json(resp, "invalid event query JSON").await?;
    let single = body.evento_xml_gzip_b64.map(|xml| SefinEventEntry {
        evento_xml_gzip_b64: Some(xml),
    });
    if body.eventos.is_none() && single.is_none() {
        return Err(NfseTransportError::Ambiguous(
            "2xx event answer without a list of events".to_owned(),
        ));
    }
    for entry in body.eventos.into_iter().flatten().chain(single) {
        if let Some(outcome) = read_ending_event(entry, expected_access_key)? {
            return Ok(outcome);
        }
    }
    Ok(QueryCancellationOutcome::NotFound)
}

/// `None` for an event that leaves the note valid.
fn read_ending_event(
    entry: SefinEventEntry,
    expected_access_key: &str,
) -> Result<Option<QueryCancellationOutcome>, NfseTransportError> {
    let xml_b64 = entry
        .evento_xml_gzip_b64
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| NfseTransportError::Ambiguous("event entry returned without XML payload".to_owned()))?;
    let event_xml = gzip_base64_decode(xml_b64).map_err(NfseTransportError::Ambiguous)?;
    let doc = parse_event_xml(&event_xml)?;
    let codes = event_codes(&doc);
    if codes.is_empty() {
        return Err(NfseTransportError::Ambiguous(
            "event XML without an event code".to_owned(),
        ));
    }
    let Some(code) = codes.iter().find(|code| ENDING_EVENTS.contains(&code.as_str())) else {
        return Ok(None);
    };
    ensure_event_of_note(&doc, expected_access_key)?;
    if code != SUBSTITUTION_EVENT {
        drop(doc);
        return Ok(Some(QueryCancellationOutcome::Cancelled { event_xml }));
    }
    let substitute_key = event_text(&doc, "chSubstituta").filter(|key| is_access_key(key));
    drop(doc);
    Ok(Some(QueryCancellationOutcome::Replaced {
        event_xml,
        substitute_key,
    }))
}

/// Our own request, `e101101`.
const OWN_CANCELLATION_EVENT: &str = "101101";
const SUBSTITUTION_EVENT: &str = "105102";
/// Events of the official schema v1.01 that end a note: by the issuer, by substitution, granted after tax
/// analysis, and ex officio.
const ENDING_EVENTS: [&str; 4] = [OWN_CANCELLATION_EVENT, SUBSTITUTION_EVENT, "105104", "305101"];

fn parse_event_xml(xml: &str) -> Result<roxmltree::Document<'_>, NfseTransportError> {
    roxmltree::Document::parse(xml).map_err(|_| NfseTransportError::Ambiguous("malformed event XML".to_owned()))
}

/// Codes of the event itself: the element `e` + six digits, or `tpEvento`. Text elsewhere does not count:
/// a block event names the events it blocks in `codEvento`.
fn event_codes(doc: &roxmltree::Document<'_>) -> Vec<String> {
    doc.descendants()
        .filter(roxmltree::Node::is_element)
        .filter_map(|node| match node.tag_name().name() {
            "tpEvento" => node.text().map(str::trim),
            name => name.strip_prefix('e'),
        })
        .filter(|code| code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

fn event_text(doc: &roxmltree::Document<'_>, tag: &str) -> Option<String> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(|v| v.trim().to_owned())
}

fn is_access_key(key: &str) -> bool {
    key.len() == 50 && key.bytes().all(|b| b.is_ascii_digit())
}

/// The event must name the note we asked about (#15).
fn ensure_event_of_note(doc: &roxmltree::Document<'_>, expected_access_key: &str) -> Result<(), NfseTransportError> {
    let digits = |raw: &str| raw.chars().filter(char::is_ascii_digit).collect::<String>();
    let expected = digits(expected_access_key);
    let found = event_text(doc, "chNFSe").map(|key| digits(&key));
    if expected.is_empty() || found.as_deref() != Some(expected.as_str()) {
        return Err(NfseTransportError::Ambiguous(
            "cancellation event XML access key does not match queried NFS-e".to_owned(),
        ));
    }
    Ok(())
}

/// The answer to our own request confirms it only with our own event.
fn is_confirmed_cancel_event_xml(xml: &str, expected_access_key: &str) -> Result<bool, NfseTransportError> {
    let doc = parse_event_xml(xml)?;
    if !event_codes(&doc).iter().any(|code| code == OWN_CANCELLATION_EVENT) {
        return Ok(false);
    }
    ensure_event_of_note(&doc, expected_access_key)?;
    Ok(true)
}

fn first_error(errors: &[SefinErrorItem], status: u16) -> (String, String) {
    if let Some(first) = errors.first() {
        let code = first.codigo.clone().unwrap_or_else(|| format!("HTTP{status}"));
        let message = first
            .descricao
            .clone()
            .unwrap_or_else(|| "Rejeição retornada pela autoridade fiscal.".to_owned());
        return (code, message);
    }
    (
        format!("HTTP{status}"),
        "Rejeição retornada pela autoridade fiscal.".to_owned(),
    )
}

fn build_authorized_note(access_key: String, xml: String) -> AuthorizedNote {
    let nfse_number = extract_xml_tag(&xml, "nNFSe").filter(|v| v.len() <= 40);
    let raw_ts = extract_issue_moment_from_xml(&xml);
    let issued_at = raw_ts.as_deref().and_then(|raw| raw.parse::<Timestamp>().ok());
    let issued_on_date = raw_ts.as_deref().and_then(extract_iso_date_prefix);
    AuthorizedNote {
        access_key: Some(access_key),
        nfse_number,
        issued_at,
        issued_on_date,
        xml,
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}
