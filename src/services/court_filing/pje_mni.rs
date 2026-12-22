//! PJe MNI 2.2.2/3.0 `CourtFiler` implementation with injectable transport and Cloud A3 / A1 auth (#359, ADR 0079).

use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::time::Timestamp;

use crate::models::FilingCredential;
use crate::models::filing_credential::{
    ACTION_MNI_AUTH, ACTION_SIGNED_HASH, KIND_A1_PFX, KIND_CLOUD_A3, OUTCOME_DENIED, OUTCOME_ERROR, OUTCOME_OK,
};
use crate::services::court_filing::cloud_a3::CloudA3Signer;
use crate::services::court_filing::credentials::{self, SecretBytes};
use crate::services::court_filing::rate_limiter::CourtFilingRateLimiter;
use crate::services::court_filing::{BoxFuture, CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult};

pub const PJE_MNI_CHANNEL: &str = "pje_mni";

pub fn pje_mni_enabled() -> bool {
    matches!(std::env::var("PJE_MNI_ENABLED").as_deref(), Ok("true" | "1" | "TRUE"))
}

pub enum MniClientAuth {
    CloudA3Signature { provider: String, signature_b64: String },
    A1Pfx { pfx: SecretBytes, pin: SecretBytes },
}

impl MniClientAuth {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::CloudA3Signature { .. } => "cloud_a3",
            Self::A1Pfx { .. } => "a1_pfx",
        }
    }
}

impl fmt::Debug for MniClientAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CloudA3Signature { provider, .. } => f
                .debug_struct("MniClientAuth::CloudA3Signature")
                .field("provider", provider)
                .field("signature_b64", &"[REDACTED]")
                .finish(),
            Self::A1Pfx { .. } => f.write_str("MniClientAuth::A1Pfx([REDACTED])"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MniResponse {
    pub protocol_number: String,
    pub filed_at: Timestamp,
    pub receipt_pdf: Vec<u8>,
    pub external_reference: Option<String>,
    pub evidence_screenshots: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MniTransportError {
    /// Error that certainly occurred before any request bytes left for the court.
    PreSend { code: &'static str, retryable: bool },
    /// Remote CAPTCHA, WAF block, HTTP 403/429, or unexpected second factor: never solved or retried.
    CaptchaOrBlock,
    /// Remote tribunal rate limit: never retried automatically.
    RateLimited,
    /// Timeout after the request may have left: unclear whether the court received it.
    TimeoutAfterSubmit,
    /// Network connection dropped after the request may have left.
    ConnectionLost,
    /// Reply arrived but could not be parsed as valid MNI XML.
    UnreadableReply,
    /// Reply exceeded the configured response size cap.
    ResponseTooLarge,
    /// Reply reported success without a protocol number (unclear result).
    MissingProtocolNumber,
    /// SOAP Fault or HTTP 5xx after sending: may mean the court processed the request.
    Fault(&'static str),
    /// Channel disabled before sending.
    Disabled,
}

pub trait MniTransport: Send + Sync {
    fn send_manifestacao<'a>(
        &'a self,
        endpoint: &'a str,
        soap_xml: &'a str,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>>;
}

/// Config-gated live MNI transport (`PJE_MNI_ENABLED=false` by default). Never reaches the network in tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveMniTransport;

impl MniTransport for LiveMniTransport {
    fn send_manifestacao<'a>(
        &'a self,
        _endpoint: &'a str,
        _soap_xml: &'a str,
        _client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>> {
        Box::pin(async {
            if !pje_mni_enabled() {
                return Err(MniTransportError::Disabled);
            }
            Err(MniTransportError::Fault("mni_homologation_required"))
        })
    }
}

#[derive(Clone, Debug)]
pub struct RecordedMniCall {
    pub endpoint: String,
    pub soap_xml: String,
    pub auth_kind: &'static str,
}

#[derive(Clone)]
enum FakeMniOutcome {
    Accepted(MniResponse),
    Error(MniTransportError),
}

/// Deterministic offline test double for `MniTransport`.
pub struct FakeMniTransport {
    outcome: FakeMniOutcome,
    calls: Mutex<Vec<RecordedMniCall>>,
}

impl FakeMniTransport {
    pub fn accept(response: MniResponse) -> Self {
        Self {
            outcome: FakeMniOutcome::Accepted(response),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn fail(err: MniTransportError) -> Self {
        Self {
            outcome: FakeMniOutcome::Error(err),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded_calls(&self) -> Vec<RecordedMniCall> {
        self.calls.lock().expect("fake mni transport lock").clone()
    }
}

impl MniTransport for FakeMniTransport {
    fn send_manifestacao<'a>(
        &'a self,
        endpoint: &'a str,
        soap_xml: &'a str,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>> {
        let record = RecordedMniCall {
            endpoint: endpoint.to_string(),
            soap_xml: soap_xml.to_string(),
            auth_kind: client_auth.kind_label(),
        };
        let outcome = self.outcome.clone();
        // `client_auth` (including any A1 SecretBytes) is dropped right here after inspecting its kind.
        drop(client_auth);
        Box::pin(async move {
            self.calls.lock().expect("fake mni transport lock").push(record);
            match outcome {
                FakeMniOutcome::Accepted(resp) => Ok(resp),
                FakeMniOutcome::Error(err) => Err(err),
            }
        })
    }
}

pub struct PjeMniCourtFiler {
    actor_user_id: i64,
    credential_id: Option<i64>,
    transport: Arc<dyn MniTransport>,
    cloud_signer: Arc<dyn CloudA3Signer>,
    rate_limiter: Arc<CourtFilingRateLimiter>,
}

impl PjeMniCourtFiler {
    pub fn new(
        actor_user_id: i64,
        credential_id: Option<i64>,
        transport: Arc<dyn MniTransport>,
        cloud_signer: Arc<dyn CloudA3Signer>,
        rate_limiter: Arc<CourtFilingRateLimiter>,
    ) -> Self {
        Self {
            actor_user_id,
            credential_id,
            transport,
            cloud_signer,
            rate_limiter,
        }
    }

    async fn execute_submit(&self, request: &FilingRequest) -> Result<FilingSubmissionResult, CourtFilerError> {
        self.rate_limiter.try_acquire(&request.court_code, PJE_MNI_CHANNEL)?;
        let endpoint = mni_endpoint_for_court(&request.court_code)?;
        let credential = credentials::resolve_active_for_actor(request.firm_id, self.actor_user_id, self.credential_id)
            .await
            .map_err(|_| CourtFilerError::validation("missing_active_credential"))?;
        let (auth, sig_b64) = self.build_auth(request, &credential).await?;
        let soap_xml = build_mni_manifestacao_soap(request, sig_b64.as_deref());
        let resp = self
            .transport
            .send_manifestacao(endpoint, &soap_xml, auth)
            .await
            .map_err(map_transport_error)?;
        Ok(FilingSubmissionResult {
            protocol_number: resp.protocol_number,
            filed_at: resp.filed_at,
            receipt_bytes: resp.receipt_pdf,
            receipt_mime: "application/pdf".to_string(),
            external_reference: resp.external_reference,
            evidence_screenshots: resp.evidence_screenshots,
        })
    }

    async fn build_auth(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
    ) -> Result<(MniClientAuth, Option<String>), CourtFilerError> {
        match credential.kind.as_str() {
            KIND_CLOUD_A3 => self.auth_cloud_a3(request, credential).await,
            KIND_A1_PFX => self.auth_a1_pfx(request, credential).await,
            _ => Err(CourtFilerError::validation("unsupported_credential_kind")),
        }
    }

    async fn auth_cloud_a3(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
    ) -> Result<(MniClientAuth, Option<String>), CourtFilerError> {
        let Some(ref_enc) = credential.cloud_credential_ref_encrypted.as_ref() else {
            return Err(CourtFilerError::validation("missing_cloud_credential_ref"));
        };
        match self
            .cloud_signer
            .sign_hash(&credential.provider, ref_enc.as_str(), &request.confirmation_sha256)
            .await
        {
            Ok(sig) => {
                self.log_usage(request, credential.id, ACTION_SIGNED_HASH, OUTCOME_OK)
                    .await?;
                let sig_b64 = sig.signature_b64.clone();
                let auth = MniClientAuth::CloudA3Signature {
                    provider: credential.provider.clone(),
                    signature_b64: sig.signature_b64,
                };
                Ok((auth, Some(sig_b64)))
            }
            Err(err) => {
                let outcome = if err.code == "cloud_a3_denied" {
                    OUTCOME_DENIED
                } else {
                    OUTCOME_ERROR
                };
                self.log_usage(request, credential.id, ACTION_SIGNED_HASH, outcome)
                    .await?;
                Err(CourtFilerError::failure(err.code, err.retryable))
            }
        }
    }

    async fn auth_a1_pfx(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
    ) -> Result<(MniClientAuth, Option<String>), CourtFilerError> {
        let Ok((pfx, pin)) = credentials::decrypt_a1_material(credential) else {
            self.log_usage(request, credential.id, ACTION_MNI_AUTH, OUTCOME_ERROR)
                .await?;
            return Err(CourtFilerError::failure("credential_decrypt_failed", false));
        };
        self.log_usage(request, credential.id, ACTION_MNI_AUTH, OUTCOME_OK)
            .await?;
        Ok((MniClientAuth::A1Pfx { pfx, pin }, None))
    }

    async fn log_usage(
        &self,
        request: &FilingRequest,
        credential_id: i64,
        action: &str,
        outcome: &str,
    ) -> Result<(), CourtFilerError> {
        credentials::append_usage_log(
            request.firm_id,
            Some(credential_id),
            Some(self.actor_user_id),
            Some(request.package_id),
            action,
            outcome,
            Some(&request.court_code),
        )
        .await
        .map_err(|_| CourtFilerError::failure("audit_log_failed", false))
    }
}

impl CourtFiler for PjeMniCourtFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(self.execute_submit(request))
    }
}

/// Builds a deterministic MNI 2.2.2/3.0 `entregarManifestacaoProcessual` SOAP/XML envelope.
pub fn build_mni_manifestacao_soap(request: &FilingRequest, signature_b64: Option<&str>) -> String {
    let mut docs_xml = String::new();
    for att in &request.attachments {
        docs_xml.push_str(&format!(
            "<mni:documento ordem=\"{}\" tipoDocumento=\"{}\" mimetype=\"{}\" hash=\"{}\" tamanho=\"{}\"/>",
            att.position,
            xml_escape(&att.role),
            xml_escape(&att.mime_type),
            xml_escape(&att.document_sha256),
            att.size_bytes
        ));
    }
    let sig_xml = signature_b64
        .map(|s| format!("<mni:assinaturaDetached>{}</mni:assinaturaDetached>", xml_escape(s)))
        .unwrap_or_default();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         xmlns:mni=\"http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/\">\
         <soapenv:Body><mni:entregarManifestacaoProcessual>\
         <mni:numeroProcesso>{}</mni:numeroProcesso>\
         <mni:tribunal>{}</mni:tribunal>\
         <mni:tipoManifestacao>{}</mni:tipoManifestacao>\
         <mni:manifestoSha256>{}</mni:manifestoSha256>\
         {}{}\
         </mni:entregarManifestacaoProcessual></soapenv:Body></soapenv:Envelope>",
        xml_escape(&request.cnj_digits),
        xml_escape(&request.court_code),
        xml_escape(&request.petition_kind),
        xml_escape(&request.confirmation_sha256),
        docs_xml,
        sig_xml,
    )
}

/// Static allowlist of known CNJ PJe court codes (`J.TR`) to explicit HTTPS MNI endpoints.
/// Never interpolates user/DB input into hostnames or URLs.
const PJE_MNI_ENDPOINTS: &[(&str, &str)] = &[
    ("4.01", "https://pje1g.trf1.jus.br/pje/intercomunicacao"),
    ("4.03", "https://pje1g.trf3.jus.br/pje/intercomunicacao"),
    ("4.05", "https://pje.trf5.jus.br/pje/intercomunicacao"),
    ("5.00", "https://pje.tst.jus.br/pje/intercomunicacao"),
    ("5.01", "https://pje.trt1.jus.br/primeirograu/intercomunicacao"),
    ("5.02", "https://pje.trt2.jus.br/primeirograu/intercomunicacao"),
    ("5.03", "https://pje.trt3.jus.br/primeirograu/intercomunicacao"),
    ("5.04", "https://pje.trt4.jus.br/primeirograu/intercomunicacao"),
    ("5.15", "https://pje.trt15.jus.br/primeirograu/intercomunicacao"),
    ("8.07", "https://pje.tjdft.jus.br/pje/intercomunicacao"),
    ("8.13", "https://pje.tjmg.jus.br/pje/intercomunicacao"),
    ("8.19", "https://tjrj.pje.jus.br/1g/intercomunicacao"),
];

/// Returns an endpoint only when verified against public documentation AND homologated.
/// Until endpoints are audited and homologated (PR 2 + per-court checklist), this returns `None`.
pub fn verified_mni_endpoint_for_court(_court_code: &str) -> Option<&'static str> {
    None
}

pub fn mni_endpoint_for_court(court_code: &str) -> Result<&'static str, CourtFilerError> {
    let trimmed = court_code.trim();
    PJE_MNI_ENDPOINTS
        .iter()
        .find_map(|(code, url)| (*code == trimmed).then_some(*url))
        .ok_or_else(|| CourtFilerError::handoff("unsupported_court_endpoint"))
}

/// Maps transport failures to `CourtFilerError`.
///
/// Safety rule (#436, ADR 0079 §3.5): anything unclear after the request may have left
/// (timeout, lost connection, unreadable/oversized reply, missing protocol, SOAP fault, block)
/// MUST become `handoff_required` with `retryable = false`, never a retry. Only errors that
/// certainly happened before sending may be marked retryable.
pub fn map_transport_error(err: MniTransportError) -> CourtFilerError {
    match err {
        MniTransportError::PreSend { code, retryable } => CourtFilerError::failure(code, retryable),
        MniTransportError::Disabled => CourtFilerError::validation("channel_disabled"),
        MniTransportError::CaptchaOrBlock => CourtFilerError::handoff("captcha_or_block"),
        MniTransportError::RateLimited => CourtFilerError::handoff("court_rate_limited"),
        MniTransportError::TimeoutAfterSubmit => CourtFilerError::handoff("timeout_after_submit"),
        MniTransportError::ConnectionLost => CourtFilerError::handoff("connection_lost_after_submit"),
        MniTransportError::UnreadableReply => CourtFilerError::handoff("unreadable_court_reply"),
        MniTransportError::ResponseTooLarge => CourtFilerError::handoff("court_reply_too_large"),
        MniTransportError::MissingProtocolNumber => CourtFilerError::handoff("missing_protocol_number"),
        MniTransportError::Fault(code) => CourtFilerError::handoff(code),
    }
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
