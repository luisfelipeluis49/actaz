//! PJe MNI 2.2.2 `CourtFiler` implementation with official CNJ schema, in-memory Vault byte
//! loading, SHA-256 verification, and injectable transport (#359, #436, ADR 0079).

use std::sync::Arc;

use crate::models::filing_credential::{
    ACTION_MNI_AUTH, ACTION_SIGNED_HASH, KIND_A1_PFX, KIND_CLOUD_A3, OUTCOME_DENIED, OUTCOME_ERROR, OUTCOME_OK,
};
use crate::models::{FilingCredential, Firm, LEVEL_SIGILOSO};
use crate::services::court_filing::cloud_a3::CloudA3Signer;
use crate::services::court_filing::credentials::{self, SecretBytes};
use crate::services::court_filing::mni_address_book::MniAddressBook;
use crate::services::court_filing::mni_cert::{IcpBrasilA1CertificateProvider, MniCertificateProvider};
use crate::services::court_filing::mni_endpoints::CourtInstance;
use crate::services::court_filing::mni_large_sends::shared_large_send_gate;
use crate::services::court_filing::mni_last_check::{ensure_own_certificate, ensure_secrecy_unchanged};
use crate::services::court_filing::mni_schema::{
    OwnedMniManifestacaoRequest, build_entregar_manifestacao_soap_async, format_mni_datetime,
};
use crate::services::court_filing::mni_send::{MniResponse, MniTransportError, map_transport_error};
use crate::services::court_filing::mni_vault::{A1SigningContext, load_verified_mni_documents};
use crate::services::court_filing::rate_limiter::CourtFilingRateLimiter;
use crate::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, Departure, FilingRequest, FilingSubmissionResult, MniClientAuth,
    MniTransport,
};

pub const PJE_MNI_CHANNEL: &str = "pje_mni";

pub fn pje_mni_enabled() -> bool {
    matches!(std::env::var("PJE_MNI_ENABLED").as_deref(), Ok("true" | "1" | "TRUE"))
}

pub struct PjeMniCourtFiler {
    actor_user_id: i64,
    credential_id: Option<i64>,
    transport: Arc<dyn MniTransport>,
    cloud_signer: Arc<dyn CloudA3Signer>,
    cert_provider: Arc<dyn MniCertificateProvider>,
    rate_limiter: Arc<CourtFilingRateLimiter>,
    addresses: MniAddressBook,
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
            addresses: MniAddressBook::LIVE,
            test_endpoint_override: None,
        }
    }

    pub fn with_cert_provider(mut self, cert_provider: Arc<dyn MniCertificateProvider>) -> Self {
        self.cert_provider = cert_provider;
        self
    }

    pub fn with_addresses(mut self, addresses: MniAddressBook) -> Self {
        self.addresses = addresses;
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
        if !self.addresses.has_production_entry(&request.court_code, instance) {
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
        self.addresses.production_url(&request.court_code, instance)
    }

    async fn execute_submit(
        &self,
        request: &FilingRequest,
        departure: &Departure,
    ) -> Result<FilingSubmissionResult, CourtFilerError> {
        if request.petition_kind == "peticao_inicial" {
            return Err(CourtFilerError::validation("initial_petition_unsupported"));
        }
        let endpoint = self.resolve_endpoint(request)?;
        let credential = credentials::resolve_active_for_actor(request.firm_id, self.actor_user_id, self.credential_id)
            .await
            .map_err(|_| CourtFilerError::validation("missing_active_credential"))?;
        let _large_send_place = shared_large_send_gate()
            .acquire_if_large(request.firm_id, attachment_bytes(request))
            .await?;
        self.rate_limiter.try_acquire(&request.court_code, PJE_MNI_CHANNEL)?;
        let auth = self.build_auth(request, &credential).await?;
        let (soap_xml, signer_cpf) = self.build_verified_soap(request, &auth).await?;
        let prepared = self
            .transport
            .prepare(endpoint, auth)
            .await
            .map_err(map_transport_error)?;
        departure.hold_claim().await?;
        self.check_once_more(request, &credential, signer_cpf.as_deref())
            .await?;
        departure.mark_left()?;
        let resp = prepared
            .send(&soap_xml)
            .await
            .map_err(|err| error_for_request(err, request))?;
        drop(soap_xml);
        Ok(accepted(resp))
    }

    /// The last questions before the request leaves: everything that can change while it was being prepared.
    async fn check_once_more(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
        signer_cpf: Option<&str>,
    ) -> Result<(), CourtFilerError> {
        self.ensure_not_revoked(request, credential.id).await?;
        if credential.kind == KIND_A1_PFX {
            ensure_own_certificate(request.firm_id, self.actor_user_id, signer_cpf).await?;
        }
        ensure_secrecy_unchanged(request).await
    }

    /// Part of the last check before the request leaves. The certificate was read before the waits for a sending slot
    /// and for the certificate reader, and a revocation or a withdrawn opt-in in the meantime stops the petition.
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

    /// The request, and the CPF read from the certificate that signed its documents.
    async fn build_verified_soap(
        &self,
        request: &FilingRequest,
        auth: &MniClientAuth,
    ) -> Result<(SecretBytes, Option<String>), CourtFilerError> {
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
        let signer_cpf = verified.manifestante_id.clone();
        let soap = build_entregar_manifestacao_soap_async(OwnedMniManifestacaoRequest {
            id_manifestante: verified.manifestante_id,
            senha_manifestante: None,
            numero_processo: request.cnj_digits.clone(),
            data_envio,
            documents: verified.documents,
        })
        .await
        .map_err(|code| CourtFilerError::failure(code, false))?;
        Ok((soap, signer_cpf))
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

fn accepted(resp: MniResponse) -> FilingSubmissionResult {
    FilingSubmissionResult {
        protocol_number: resp.protocol_number,
        filed_at: resp.filed_at,
        receipt_bytes: resp.receipt_pdf,
        receipt_mime: "application/pdf".to_string(),
        external_reference: resp.external_reference,
        evidence_screenshots: resp.evidence_screenshots,
    }
}

fn attachment_bytes(request: &FilingRequest) -> i64 {
    request
        .attachments
        .iter()
        .fold(0i64, |acc, a| acc.saturating_add(a.size_bytes.max(0)))
}

/// The court's own words are not kept for a confidential case.
fn error_for_request(err: MniTransportError, request: &FilingRequest) -> CourtFilerError {
    let mut mapped = map_transport_error(err);
    if is_confidential(request) {
        mapped.court_message = None;
    }
    mapped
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
        Box::pin(async move { self.execute_submit(request, &Departure::unclaimed()).await })
    }

    fn submit_tracked<'a>(
        &'a self,
        request: &'a FilingRequest,
        departure: &'a Departure,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(self.execute_submit(request, departure))
    }
}
