//! PJe MNI 2.2.2 `CourtFiler` implementation with official CNJ schema, in-memory Vault byte
//! loading, SHA-256 verification, and injectable transport (#359, #436, ADR 0079).

use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::time::Timestamp;

use crate::models::filing_credential::{
    ACTION_MNI_AUTH, ACTION_SIGNED_HASH, KIND_A1_PFX, KIND_CLOUD_A3, OUTCOME_DENIED, OUTCOME_ERROR, OUTCOME_OK,
};
use crate::models::{FilingCredential, Firm, LEVEL_SIGILOSO};
use crate::services::court_filing::cloud_a3::CloudA3Signer;
use crate::services::court_filing::credentials::{self, SecretBytes};
use crate::services::court_filing::mni_cert::{IcpBrasilA1CertificateProvider, MniCertificateProvider};
use crate::services::court_filing::mni_endpoints::{
    CourtInstance, mni_endpoint_entry_for_instance, mni_endpoint_for_court_instance,
};
use crate::services::court_filing::mni_schema::{
    OwnedMniManifestacaoRequest, build_entregar_manifestacao_soap_async, format_mni_datetime,
};
use crate::services::court_filing::mni_vault::{A1SigningContext, load_verified_mni_documents, shared_large_send_gate};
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
    /// Remote CAPTCHA, WAF block, HTTP 3xx/403, or unexpected second factor: never solved or retried.
    CaptchaOrBlock,
    /// Remote tribunal rate limit (HTTP 429): never retried automatically.
    RateLimited,
    /// Timeout after the request may have left: unclear whether the court received it.
    TimeoutAfterSubmit,
    /// Network connection dropped after the request may have left.
    ConnectionLost,
    /// Reply arrived but could not be parsed as valid MNI 2.2.2 XML or valid receipt PDF.
    UnreadableReply,
    /// Reply exceeded the configured response size cap.
    ResponseTooLarge,
    /// Reply reported success without a protocol number (unclear result).
    MissingProtocolNumber,
    /// SOAP Fault, HTTP 5xx, or court rejection after sending: may mean the court processed the act.
    Fault(&'static str),
    /// Court rejection or fault carrying a sanitized, length-capped `<mensagem>` from the court (#457).
    FaultWithMessage { code: &'static str, court_message: String },
    /// Any unclear/error reply that still carried a readable protocol number from the court (#457).
    HandoffWithProtocol {
        code: &'static str,
        protocol_number: String,
        protocol_unconfirmed: bool,
        secondary_protocol: Option<String>,
        court_message: Option<String>,
    },
    /// Channel disabled before sending.
    Disabled,
}

pub trait MniTransport: Send + Sync {
    fn send_manifestacao<'a>(
        &'a self,
        endpoint: &'a str,
        soap_xml: &'a SecretBytes,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>>;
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

/// Deterministic offline test double for `MniTransport`. Never reaches the network.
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
        soap_xml: &'a SecretBytes,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>> {
        let record = RecordedMniCall {
            endpoint: endpoint.to_string(),
            soap_xml: soap_xml.as_str().unwrap_or_default().to_string(),
            auth_kind: client_auth.kind_label(),
        };
        let outcome = self.outcome.clone();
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
    cert_provider: Arc<dyn MniCertificateProvider>,
    rate_limiter: Arc<CourtFilingRateLimiter>,
    test_endpoint_override: Option<&'static str>,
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
            cert_provider: Arc::new(IcpBrasilA1CertificateProvider),
            rate_limiter,
            test_endpoint_override: None,
        }
    }

    pub fn with_cert_provider(mut self, cert_provider: Arc<dyn MniCertificateProvider>) -> Self {
        self.cert_provider = cert_provider;
        self
    }

    /// Overrides the court endpoint strictly for offline tests (production always uses the
    /// verified & homologated allowlist in `mni_endpoints`).
    pub fn with_test_endpoint(mut self, endpoint: &'static str) -> Self {
        self.test_endpoint_override = Some(endpoint);
        self
    }

    fn resolve_endpoint(&self, request: &FilingRequest) -> Result<&'static str, CourtFilerError> {
        let Some(instance) = CourtInstance::parse(request.case_instance.as_deref()) else {
            return Err(CourtFilerError::validation("instance_unknown"));
        };
        let on_appeal = request.case_phase.as_deref().map(str::trim) == Some("appeal");
        if on_appeal && instance == CourtInstance::First {
            return Err(CourtFilerError::validation("case_on_appeal"));
        }
        if mni_endpoint_entry_for_instance(&request.court_code, instance).is_none() {
            return Err(CourtFilerError::validation(
                if on_appeal || instance != CourtInstance::First {
                    "case_on_appeal"
                } else {
                    "instance_unsupported"
                },
            ));
        }
        if let Some(ep) = self.test_endpoint_override {
            return Ok(ep);
        }
        mni_endpoint_for_court_instance(&request.court_code, Some(instance))
    }

    async fn execute_submit(&self, request: &FilingRequest) -> Result<FilingSubmissionResult, CourtFilerError> {
        if request.petition_kind == "peticao_inicial" {
            return Err(CourtFilerError::validation("initial_petition_unsupported"));
        }
        let endpoint = self.resolve_endpoint(request)?;
        let credential = credentials::resolve_active_for_actor(request.firm_id, self.actor_user_id, self.credential_id)
            .await
            .map_err(|_| CourtFilerError::validation("missing_active_credential"))?;
        let total_bytes: i64 = request
            .attachments
            .iter()
            .fold(0i64, |acc, a| acc.saturating_add(a.size_bytes.max(0)));
        let _large_send_permit = shared_large_send_gate().acquire_if_large(total_bytes).await?;
        self.rate_limiter.try_acquire(&request.court_code, PJE_MNI_CHANNEL)?;
        let auth = self.build_auth(request, &credential).await?;
        let soap_xml = self.build_verified_soap(request, &auth).await?;
        self.ensure_not_revoked(request, credential.id).await?;
        let hide_court_message = is_confidential(request);
        let resp = self
            .transport
            .send_manifestacao(endpoint, &soap_xml, auth)
            .await
            .map_err(|err| {
                let mut mapped = map_transport_error(err);
                if hide_court_message {
                    mapped.court_message = None;
                }
                mapped
            })?;
        drop(soap_xml);
        Ok(FilingSubmissionResult {
            protocol_number: resp.protocol_number,
            filed_at: resp.filed_at,
            receipt_bytes: resp.receipt_pdf,
            receipt_mime: "application/pdf".to_string(),
            external_reference: resp.external_reference,
            evidence_screenshots: resp.evidence_screenshots,
        })
    }

    /// The certificate was read before the waits for a sending slot and for the certificate reader. A
    /// revocation or a withdrawn opt-in in the meantime must still stop the petition.
    async fn ensure_not_revoked(&self, request: &FilingRequest, credential_id: i64) -> Result<(), CourtFilerError> {
        let credential =
            credentials::resolve_active_for_actor(request.firm_id, self.actor_user_id, Some(credential_id))
                .await
                .map_err(|_| CourtFilerError::validation("missing_active_credential"))?;
        if credential.kind == KIND_A1_PFX {
            self.ensure_a1_custody_enabled(request, credential_id).await?;
        }
        Ok(())
    }

    async fn ensure_a1_custody_enabled(
        &self,
        request: &FilingRequest,
        credential_id: i64,
    ) -> Result<(), CourtFilerError> {
        let firm = Firm::find(request.firm_id)
            .await
            .map_err(|_| CourtFilerError::failure("firm_lookup_failed", false))?
            .ok_or_else(|| CourtFilerError::validation("firm_a1_custody_disabled"))?;
        if !firm.court_filing_a1_custody_enabled {
            self.log_usage(request, credential_id, ACTION_MNI_AUTH, OUTCOME_DENIED)
                .await?;
            return Err(CourtFilerError::validation("firm_a1_custody_disabled"));
        }
        Ok(())
    }

    async fn build_verified_soap(
        &self,
        request: &FilingRequest,
        auth: &MniClientAuth,
    ) -> Result<SecretBytes, CourtFilerError> {
        let data_envio = format_mni_datetime(laravel::now().timestamp());
        let signing = match auth {
            MniClientAuth::A1Pfx { pfx, pin } => Some(A1SigningContext {
                provider: self.cert_provider.as_ref(),
                pfx,
                pin,
                signed_at_mni: &data_envio,
            }),
            MniClientAuth::CloudA3Signature { .. } => None,
        };
        let verified = load_verified_mni_documents(request, signing.as_ref()).await?;
        build_entregar_manifestacao_soap_async(OwnedMniManifestacaoRequest {
            id_manifestante: verified.manifestante_id,
            senha_manifestante: None,
            numero_processo: request.cnj_digits.clone(),
            data_envio,
            documents: verified.documents,
        })
        .await
        .map_err(|code| CourtFilerError::failure(code, false))
    }

    async fn build_auth(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
    ) -> Result<MniClientAuth, CourtFilerError> {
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
    ) -> Result<MniClientAuth, CourtFilerError> {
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
                Ok(MniClientAuth::CloudA3Signature {
                    provider: credential.provider.clone(),
                    signature_b64: sig.signature_b64,
                })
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
    ) -> Result<MniClientAuth, CourtFilerError> {
        self.ensure_a1_custody_enabled(request, credential.id).await?;
        let Ok((pfx, pin)) = credentials::decrypt_a1_material(credential) else {
            self.log_usage(request, credential.id, ACTION_MNI_AUTH, OUTCOME_ERROR)
                .await?;
            return Err(CourtFilerError::failure("credential_decrypt_failed", false));
        };
        self.log_usage(request, credential.id, ACTION_MNI_AUTH, OUTCOME_OK)
            .await?;
        Ok(MniClientAuth::A1Pfx { pfx, pin })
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

/// The court's own words can quote the petition, so they are dropped when the case or any attachment is sealed.
fn is_confidential(request: &FilingRequest) -> bool {
    request.case_is_sealed
        || request.case_confidentiality_level == LEVEL_SIGILOSO
        || request
            .attachments
            .iter()
            .any(|a| a.is_sealed || a.confidentiality_level == LEVEL_SIGILOSO)
}

impl CourtFiler for PjeMniCourtFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn credential_id(&self) -> Option<i64> {
        self.credential_id
    }

    fn submit<'a>(
        &'a self,
        request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(self.execute_submit(request))
    }
}

/// Maps transport failures to `CourtFilerError`.
///
/// Safety rule (#436, #457, ADR 0079 §3.5): anything unclear after the request may have left
/// (timeout, lost connection, unreadable/oversized reply, missing protocol, SOAP fault, block)
/// MUST become `handoff_required` with `retryable = false`, never a retry, and MUST preserve
/// any readable protocol number from the court reply.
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
        MniTransportError::FaultWithMessage { code, court_message } => {
            CourtFilerError::handoff(code).with_court_message(Some(court_message))
        }
        MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            protocol_unconfirmed,
            secondary_protocol,
            court_message,
        } => CourtFilerError::handoff_with_protocol(code, protocol_number, protocol_unconfirmed, secondary_protocol)
            .with_court_message(court_message),
    }
}
