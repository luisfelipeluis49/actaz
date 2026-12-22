//! Sistema Nacional NFS-e (Sefin Nacional v1.01) REST + mTLS provider implementation (#439, ADR 0086).

use std::time::Duration;

use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::json;

use crate::services::certificates::{
    LoadedA1Certificate, XmlSignatureAlgorithm, mtls_client_builder, sign_xml_enveloped,
};

use super::provider::{
    AuthorizedNote, BoxFuture, CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest,
    NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryDpsOutcome, QueryDpsRequest,
    TestModeCapability,
};
use super::xml::{
    CancelEventPayload, DpsPayload, build_cancel_event_id, build_cancel_event_xml, build_dps_id, build_dps_xml,
    gzip_base64_decode, gzip_base64_encode,
};

pub const SEFIN_HOMOLOGACAO_BASE_URL: &str = "https://sefin.producaorestrita.nfse.gov.br/API/SefinNacional";
pub const SEFIN_PRODUCAO_BASE_URL: &str = "https://sefin.nfse.gov.br/SefinNacional";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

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
        Ok(build_dps_id(
            &payload.municipality_ibge,
            &payload.issuer_cnpj,
            &payload.document_series,
            payload.document_number,
        ))
    }

    fn build_and_sign_emission(
        &self,
        payload: &NfseEmissionPayload,
        document_id: &str,
        cert: &LoadedA1Certificate,
    ) -> Result<String, NfseTransportError> {
        let dps = DpsPayload::from_emission(payload, document_id)?;
        let unsigned = build_dps_xml(&dps);
        sign_xml_enveloped(cert, &unsigned, document_id, XmlSignatureAlgorithm::RsaSha256)
            .map_err(|_| NfseTransportError::Config("failed to sign DPS XML".to_owned()))
    }

    fn emit_dps<'a>(
        &'a self,
        request: EmitDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<EmitDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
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
            let lookup: DpsLookupResponse = resp
                .json()
                .await
                .map_err(|_| NfseTransportError::Ambiguous("invalid DPS lookup JSON".to_owned()))?;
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
            });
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
            parse_cancel_response(resp).await
        })
    }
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
    #[serde(alias = "Erros", alias = "erros", default)]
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
    #[serde(alias = "Erros", alias = "erros", default)]
    erros: Vec<SefinErrorItem>,
}

fn map_reqwest_err(err: reqwest::Error) -> NfseTransportError {
    if err.is_timeout() {
        NfseTransportError::Timeout
    } else {
        NfseTransportError::Ambiguous("transport failure".to_owned())
    }
}

async fn parse_emit_response(resp: reqwest::Response) -> Result<EmitDpsOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    let body: SefinEmitResponse = resp
        .json()
        .await
        .map_err(|_| NfseTransportError::Ambiguous(format!("non-JSON HTTP {status}")))?;
    if (200..300).contains(&status)
        && let (Some(key), Some(xml_b64)) = (body.chave_acesso, body.nfse_xml_gzip_b64)
    {
        let xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
        return Ok(EmitDpsOutcome::Authorized(build_authorized_note(key, xml)));
    }
    if (400..500).contains(&status) {
        let (code, message) = first_error(&body.erros, status);
        return Ok(EmitDpsOutcome::Rejected { code, message });
    }
    Err(NfseTransportError::Ambiguous(format!("HTTP {status}")))
}

async fn parse_lookup_nfse_response(
    resp: reqwest::Response,
    fallback_key: &str,
) -> Result<QueryDpsOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    if status == 404 {
        return Ok(QueryDpsOutcome::NotFound);
    }
    if !(200..300).contains(&status) {
        return Err(NfseTransportError::Ambiguous(format!("HTTP {status}")));
    }
    let body: SefinEmitResponse = resp
        .json()
        .await
        .map_err(|_| NfseTransportError::Ambiguous("invalid NFS-e lookup JSON".to_owned()))?;
    let xml_b64 = body
        .nfse_xml_gzip_b64
        .ok_or_else(|| NfseTransportError::Ambiguous("missing nfseXmlGZipB64".to_owned()))?;
    let xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
    let key = body.chave_acesso.unwrap_or_else(|| fallback_key.to_owned());
    Ok(QueryDpsOutcome::Found(build_authorized_note(key, xml)))
}

async fn parse_cancel_response(resp: reqwest::Response) -> Result<CancelNfseOutcome, NfseTransportError> {
    let status = resp.status().as_u16();
    let body: SefinEventResponse = resp
        .json()
        .await
        .map_err(|_| NfseTransportError::Ambiguous(format!("non-JSON HTTP {status}")))?;
    if (200..300).contains(&status)
        && let Some(xml_b64) = body.evento_xml_gzip_b64
    {
        let event_xml = gzip_base64_decode(&xml_b64).map_err(NfseTransportError::Ambiguous)?;
        return Ok(CancelNfseOutcome::Cancelled { event_xml });
    }
    if (400..500).contains(&status) {
        let (code, message) = first_error(&body.erros, status);
        return Ok(CancelNfseOutcome::Rejected { code, message });
    }
    Err(NfseTransportError::Ambiguous(format!("HTTP {status}")))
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
    let nfse_number = extract_xml_tag(&xml, "nNFSe").unwrap_or_else(|| access_key.clone());
    let issued_at = extract_xml_tag(&xml, "dhProc")
        .and_then(|raw| raw.parse::<Timestamp>().ok())
        .unwrap_or_else(|| laravel::now().timestamp());
    AuthorizedNote {
        access_key: Some(access_key),
        nfse_number,
        issued_at,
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
