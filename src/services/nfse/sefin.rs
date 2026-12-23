//! Sistema Nacional NFS-e (Sefin Nacional v1.01) REST + mTLS provider implementation (#439, ADR 0086).

use std::time::Duration;

use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::services::certificates::{
    LoadedA1Certificate, XmlSignatureAlgorithm, mtls_client_builder, sign_xml_enveloped,
};

use super::note_verify::extract_iso_date_prefix;
use super::provider::{
    AuthorizedNote, BoxFuture, CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest,
    NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest, TestModeCapability,
};
use super::xml::{
    CancelEventPayload, DpsPayload, build_cancel_event_id, build_cancel_event_xml, build_dps_id, build_dps_xml,
    gzip_base64_decode, gzip_base64_encode,
};

pub const SEFIN_HOMOLOGACAO_BASE_URL: &str = "https://sefin.producaorestrita.nfse.gov.br/API/SefinNacional";
pub const SEFIN_PRODUCAO_BASE_URL: &str = "https://sefin.nfse.gov.br/SefinNacional";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum JSON response size read from Sefin Nacional (2 MiB, L1).
pub const MAX_SEFIN_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Sefin Nacional API client (REST/JSON over rustls mTLS).
#[derive(Clone, Debug)]
pub struct SefinNacionalProvider {
    homologacao_base_url: String,
    producao_base_url: String,
    extra_root_ca_der: Option<Vec<u8>>,
}

impl Default for SefinNacionalProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SefinNacionalProvider {
    pub fn new() -> Self {
        Self {
            homologacao_base_url: SEFIN_HOMOLOGACAO_BASE_URL.to_owned(),
            producao_base_url: SEFIN_PRODUCAO_BASE_URL.to_owned(),
            extra_root_ca_der: None,
        }
    }

    /// Creates a provider pointing to a custom base URL (used strictly for loopback mock server tests).
    pub fn with_base_urls(homologacao: String, producao: String, extra_root_ca_der: Option<Vec<u8>>) -> Self {
        Self {
            homologacao_base_url: homologacao.trim_end_matches('/').to_owned(),
            producao_base_url: producao.trim_end_matches('/').to_owned(),
            extra_root_ca_der,
        }
    }

    fn base_url(&self, env: NfseEnvironment) -> &str {
        match env {
            NfseEnvironment::Homologacao => &self.homologacao_base_url,
            NfseEnvironment::Producao => &self.producao_base_url,
        }
    }

    fn build_client(&self, cert: &LoadedA1Certificate) -> Result<reqwest::Client, NfseTransportError> {
        let mut builder =
            mtls_client_builder(cert, REQUEST_TIMEOUT).map_err(|err| NfseTransportError::Config(err.to_string()))?;
        if let Some(ca_der) = &self.extra_root_ca_der {
            let ca = reqwest::Certificate::from_der(ca_der)
                .map_err(|_| NfseTransportError::Config("invalid test root CA".to_owned()))?;
            builder = builder.add_root_certificate(ca);
        }
        builder
            .build()
            .map_err(|_| NfseTransportError::Config("failed to build mTLS HTTP client".to_owned()))
    }
}

impl NfseProvider for SefinNacionalProvider {
    fn code(&self) -> &'static str {
        "sefin_nacional"
    }

    fn test_mode_capability(&self) -> TestModeCapability {
        TestModeCapability::Sandbox
    }

    fn deterministic_document_id(&self, payload: &NfseEmissionPayload) -> Result<String, NfseTransportError> {
        build_dps_id(
            &payload.municipality_ibge,
            &payload.issuer_cnpj,
            &payload.document_series,
            payload.document_number,
        )
    }

    fn build_and_sign_emission(
        &self,
        payload: &NfseEmissionPayload,
        document_id: &str,
        cert: &LoadedA1Certificate,
    ) -> Result<String, NfseTransportError> {
        let dps = DpsPayload::from_emission(payload, document_id)?;
        let unsigned = build_dps_xml(&dps)?;
        sign_xml_enveloped(cert, &unsigned, document_id, XmlSignatureAlgorithm::RsaSha256)
            .map_err(|_| NfseTransportError::Config("failed to sign DPS XML".to_owned()))
    }

    fn emit_dps<'a>(
        &'a self,
        request: EmitDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<EmitDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            // Last barrier before a real note: the handlers refuse earlier, with a message for the user.
            if request.environment == NfseEnvironment::Producao && !super::NFSE_PRODUCTION_RELEASED {
                return Err(NfseTransportError::Config(
                    "production issuing is not released".to_owned(),
                ));
            }
            let client = self.build_client(request.cert)?;
            let encoded = gzip_base64_encode(request.signed_xml)
                .map_err(|_| NfseTransportError::Config("failed to compress DPS XML".to_owned()))?;
            let url = format!("{}/nfse", self.base_url(request.environment));
            let resp = client
                .post(&url)
                .json(&json!({ "dpsXmlGZipB64": encoded }))
                .send()
                .await
                .map_err(map_reqwest_err)?;
            parse_emit_response(resp).await
        })
    }

    fn query_by_dps_id<'a>(
        &'a self,
        request: QueryDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            let client = self.build_client(request.cert)?;
            let base = self.base_url(request.environment);
            let dps_url = format!("{base}/dps/{}", request.dps_id);
            let resp = client.get(&dps_url).send().await.map_err(map_reqwest_err)?;
            if resp.status().as_u16() == 404 {
                return Ok(QueryDpsOutcome::NotFound);
            }
            if !resp.status().is_success() {
                return Err(NfseTransportError::Ambiguous(format!(
                    "HTTP {}",
                    resp.status().as_u16()
                )));
            }
            let lookup: DpsLookupResponse = read_bounded_json(resp, "invalid DPS lookup JSON").await?;
            let nfse_url = format!("{base}/nfse/{}", lookup.chave_acesso);
            let nfse_resp = client.get(&nfse_url).send().await.map_err(map_reqwest_err)?;
            parse_lookup_nfse_response(nfse_resp, &lookup.chave_acesso).await
        })
    }

    fn cancel_nfse<'a>(
        &'a self,
        request: CancelNfseRequest<'a>,
    ) -> BoxFuture<'a, Result<CancelNfseOutcome, NfseTransportError>> {
        Box::pin(async move {
            let access_key = request
                .access_key
                .filter(|v| !v.is_empty())
                .ok_or_else(|| NfseTransportError::Config("missing access_key for Sefin cancellation".to_owned()))?;
            let event_xml = build_cancel_event_xml(&CancelEventPayload {
                environment: request.environment,
                event_at_iso: request.event_at_iso.to_owned(),
                issuer_cnpj: request.issuer_cnpj.to_owned(),
                access_key: access_key.to_owned(),
                reason_code: request.reason_code.to_owned(),
                reason_text: request.reason_text.to_owned(),
            })?;
            let event_id = build_cancel_event_id(access_key);
            let signed_event =
                sign_xml_enveloped(request.cert, &event_xml, &event_id, XmlSignatureAlgorithm::RsaSha256)
                    .map_err(|_| NfseTransportError::Config("failed to sign cancellation event XML".to_owned()))?;
            let client = self.build_client(request.cert)?;
            let encoded = gzip_base64_encode(&signed_event)
                .map_err(|_| NfseTransportError::Config("failed to compress event XML".to_owned()))?;
            let url = format!("{}/nfse/{access_key}/eventos", self.base_url(request.environment));
            let resp = client
                .post(&url)
                .json(&json!({ "pedidoRegistroEventoXmlGZipB64": encoded }))
                .send()
                .await
                .map_err(map_reqwest_err)?;
            parse_cancel_response(resp, access_key).await
        })
    }

    fn query_cancellation_event<'a>(
        &'a self,
        request: QueryCancellationRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryCancellationOutcome, NfseTransportError>> {
        Box::pin(async move {
            let access_key = request
                .access_key
                .filter(|v| !v.is_empty())
                .ok_or_else(|| NfseTransportError::Config("missing access_key for event query".to_owned()))?;
            let client = self.build_client(request.cert)?;
            let url = format!("{}/nfse/{access_key}/eventos", self.base_url(request.environment));
            let resp = client.get(&url).send().await.map_err(map_reqwest_err)?;
            parse_event_query_response(resp, access_key).await
        })
    }
}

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
struct DpsLookupResponse {
    #[serde(rename = "chaveAcesso")]
    chave_acesso: String,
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

fn map_reqwest_err(err: reqwest::Error) -> NfseTransportError {
    if err.is_timeout() {
        NfseTransportError::Timeout
    } else {
        NfseTransportError::Ambiguous("transport failure".to_owned())
    }
}

async fn read_bounded_json<T: DeserializeOwned>(
    mut resp: reqwest::Response,
    label: &str,
) -> Result<T, NfseTransportError> {
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_err)? {
        if buf.len().saturating_add(chunk.len()) > MAX_SEFIN_JSON_BYTES {
            return Err(NfseTransportError::Ambiguous("response exceeds size limit".to_owned()));
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).map_err(|_| NfseTransportError::Ambiguous(label.to_owned()))
}

/// Only HTTP 400/422 with explicit non-duplicate business errors count as a rejection.
/// `E0014` (duplicate DPS) and every non-business 4xx (401/403/408/409/429) or 5xx are `Ambiguous` -> `incerta` (B1).
async fn parse_emit_response(resp: reqwest::Response) -> Result<EmitDpsOutcome, NfseTransportError> {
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
async fn parse_lookup_nfse_response(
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

async fn parse_cancel_response(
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

async fn parse_event_query_response(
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
