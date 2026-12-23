//! Bounded reading and classification of Sefin Nacional JSON replies (#439, ADR 0086).

use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::note_verify::extract_iso_date_prefix;
use super::provider::{
    AuthorizedNote, CancelNfseOutcome, EmitDpsOutcome, NfseTransportError, QueryCancellationOutcome, QueryDpsOutcome,
};
use super::wire::read_bounded_body;
use super::xml::gzip_base64_decode;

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
    #[serde(
        alias = "eventos",
        alias = "Eventos",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    eventos: Vec<SefinEventEntry>,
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
/// `E0014` (duplicate DPS) and every non-business 4xx (401/403/408/409/429) or 5xx are `Ambiguous` -> `incerta` (B1).
pub(super) async fn parse_emit_response(resp: reqwest::Response) -> Result<EmitDpsOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) && !matches!(status, 400 | 422) {
        return Err(NfseTransportError::Ambiguous(format!("HTTP {status}")));
    }
    let body: SefinEmitResponse = read_bounded_json(resp, &format!("non-JSON HTTP {status}")).await?;
    if (200..300).contains(&status)
        && let (Some(key), Some(xml_b64)) = (body.chave_acesso, body.nfse_xml_gzip_b64)
    {
        let xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
        return Ok(EmitDpsOutcome::Authorized(build_authorized_note(key, xml)));
    }
    if matches!(status, 400 | 422) && !body.erros.is_empty() {
        if has_duplicate_dps_error(&body.erros) {
            return Err(NfseTransportError::Ambiguous(
                "E0014: DPS already exists at provider".to_owned(),
            ));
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

/// After `GET /dps/{id}` already returned a `chaveAcesso`, a `404` on `GET /nfse/{chave}` is
/// UNCLEAR (propagation lag or inconsistency), NEVER `NotFound` (B1).
pub(super) async fn parse_lookup_nfse_response(
    resp: reqwest::Response,
    fallback_key: &str,
) -> Result<QueryDpsOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(NfseTransportError::Ambiguous(format!(
            "HTTP {status} fetching NFS-e after chaveAcesso found"
        )));
    }
    let body: SefinEmitResponse = read_bounded_json(resp, "invalid NFS-e lookup JSON").await?;
    let xml_b64 = body
        .nfse_xml_gzip_b64
        .ok_or_else(|| NfseTransportError::Ambiguous("missing nfseXmlGZipB64".to_owned()))?;
    let xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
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
    for entry in body.eventos {
        if let Some(xml) = decode_cancel_event_entry(entry, expected_access_key)? {
            return Ok(QueryCancellationOutcome::Cancelled { event_xml: xml });
        }
    }
    if let Some(xml_b64) = body.evento_xml_gzip_b64 {
        let xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
        if is_confirmed_cancel_event_xml(&xml, expected_access_key)? {
            return Ok(QueryCancellationOutcome::Cancelled { event_xml: xml });
        }
    }
    Ok(QueryCancellationOutcome::NotFound)
}

fn decode_cancel_event_entry(
    entry: SefinEventEntry,
    expected_access_key: &str,
) -> Result<Option<String>, NfseTransportError> {
    let xml_b64 = entry
        .evento_xml_gzip_b64
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| NfseTransportError::Ambiguous("event entry returned without XML payload".to_owned()))?;
    let xml = gzip_base64_decode(xml_b64).map_err(NfseTransportError::Ambiguous)?;
    if is_confirmed_cancel_event_xml(&xml, expected_access_key)? {
        return Ok(Some(xml));
    }
    Ok(None)
}

/// Parses the decoded event XML element (never raw string `.contains("101101")`) and verifies that
/// its `<chNFSe>` matches the queried `expected_access_key` (#15).
fn is_confirmed_cancel_event_xml(xml: &str, expected_access_key: &str) -> Result<bool, NfseTransportError> {
    let doc =
        roxmltree::Document::parse(xml).map_err(|_| NfseTransportError::Ambiguous("malformed event XML".to_owned()))?;
    let has_e101101 = doc
        .descendants()
        .any(|n| n.is_element() && n.tag_name().name() == "e101101");
    let has_tp_101101 = doc
        .descendants()
        .any(|n| n.is_element() && n.tag_name().name() == "tpEvento" && n.text().map(str::trim) == Some("101101"));
    if !has_e101101 && !has_tp_101101 {
        return Ok(false);
    }
    let expected_digits: String = expected_access_key.chars().filter(char::is_ascii_digit).collect();
    let found_key = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "chNFSe")
        .and_then(|n| n.text())
        .map(|v| v.chars().filter(char::is_ascii_digit).collect::<String>());
    if found_key.as_deref() != Some(expected_digits.as_str()) || expected_digits.is_empty() {
        return Err(NfseTransportError::Ambiguous(
            "cancellation event XML access key does not match queried NFS-e".to_owned(),
        ));
    }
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
    let raw_ts = extract_xml_tag(&xml, "dhProc").or_else(|| extract_xml_tag(&xml, "dhEmi"));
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
