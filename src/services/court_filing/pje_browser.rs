//! Controlled PJe browser RPA `CourtFiler` with strict zero-CAPTCHA-bypass guardrails (#359, ADR 0079).

use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::time::Timestamp;

use crate::models::FilingCredential;
use crate::models::filing_credential::{ACTION_RPA_AUTH, KIND_A1_PFX, KIND_CLOUD_A3, OUTCOME_ERROR, OUTCOME_OK};
use crate::services::court_filing::credentials::{self, SecretBytes};
use crate::services::court_filing::rate_limiter::CourtFilingRateLimiter;
use crate::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, Departure, FilingRequest, FilingSubmissionResult,
};

pub const PJE_BROWSER_CHANNEL: &str = "pje_browser";

/// Controlled browser RPA runner is not implemented yet (#436, ADR 0079); always returns `false`.
pub fn pje_rpa_enabled() -> bool {
    false
}

pub enum BrowserAuthMaterial {
    CloudA3 {
        provider: String,
        credential_ref: SecretBytes,
    },
    A1Pfx {
        pfx: SecretBytes,
        pin: SecretBytes,
    },
}

impl BrowserAuthMaterial {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::CloudA3 { .. } => "cloud_a3",
            Self::A1Pfx { .. } => "a1_pfx",
        }
    }
}

impl fmt::Debug for BrowserAuthMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BrowserAuthMaterial([REDACTED])")
    }
}

pub struct BrowserFilingInput {
    pub firm_id: i64,
    pub package_id: i64,
    pub cnj_digits: String,
    pub court_code: String,
    pub petition_kind: String,
    pub confirmation_sha256: String,
    pub auth: BrowserAuthMaterial,
}

#[derive(Clone, Debug)]
pub enum BrowserFilingOutcome {
    Submitted {
        protocol_number: String,
        filed_at: Timestamp,
        receipt_pdf: Vec<u8>,
        external_reference: Option<String>,
        evidence_screenshots: Vec<Vec<u8>>,
    },
    CaptchaDetected,
    CourtBlocked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserFilingError {
    Disabled,
    TimeoutAfterSubmit,
    PortalError(&'static str),
}

pub trait BrowserFilingRunner: Send + Sync {
    fn execute<'a>(
        &'a self,
        input: BrowserFilingInput,
    ) -> BoxFuture<'a, Result<BrowserFilingOutcome, BrowserFilingError>>;
}

/// Config-gated live browser RPA runner (`PJE_RPA_ENABLED=false` by default). Never reaches the network in tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveBrowserFilingRunner;

impl BrowserFilingRunner for LiveBrowserFilingRunner {
    fn execute<'a>(
        &'a self,
        _input: BrowserFilingInput,
    ) -> BoxFuture<'a, Result<BrowserFilingOutcome, BrowserFilingError>> {
        Box::pin(async {
            if !pje_rpa_enabled() {
                return Err(BrowserFilingError::Disabled);
            }
            Err(BrowserFilingError::PortalError("rpa_runner_unconfigured"))
        })
    }
}

#[derive(Clone, Debug)]
pub struct RecordedBrowserCall {
    pub court_code: String,
    pub cnj_digits: String,
    pub auth_kind: &'static str,
}

#[derive(Clone)]
enum FakeBrowserBehavior {
    Outcome(BrowserFilingOutcome),
    Error(BrowserFilingError),
}

/// Deterministic offline test double for `BrowserFilingRunner`.
pub struct FakeBrowserFilingRunner {
    behavior: FakeBrowserBehavior,
    calls: Mutex<Vec<RecordedBrowserCall>>,
}

impl FakeBrowserFilingRunner {
    pub fn with_outcome(outcome: BrowserFilingOutcome) -> Self {
        Self {
            behavior: FakeBrowserBehavior::Outcome(outcome),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn with_error(err: BrowserFilingError) -> Self {
        Self {
            behavior: FakeBrowserBehavior::Error(err),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded_calls(&self) -> Vec<RecordedBrowserCall> {
        self.calls.lock().expect("fake browser runner lock").clone()
    }
}

impl BrowserFilingRunner for FakeBrowserFilingRunner {
    fn execute<'a>(
        &'a self,
        input: BrowserFilingInput,
    ) -> BoxFuture<'a, Result<BrowserFilingOutcome, BrowserFilingError>> {
        let record = RecordedBrowserCall {
            court_code: input.court_code,
            cnj_digits: input.cnj_digits,
            auth_kind: input.auth.kind_label(),
        };
        let behavior = self.behavior.clone();
        drop(input.auth);
        Box::pin(async move {
            self.calls.lock().expect("fake browser runner lock").push(record);
            match behavior {
                FakeBrowserBehavior::Outcome(outcome) => Ok(outcome),
                FakeBrowserBehavior::Error(err) => Err(err),
            }
        })
    }
}

pub struct PjeBrowserCourtFiler {
    actor_user_id: i64,
    credential_id: Option<i64>,
    runner: Arc<dyn BrowserFilingRunner>,
    rate_limiter: Arc<CourtFilingRateLimiter>,
}

impl PjeBrowserCourtFiler {
    pub fn new(
        actor_user_id: i64,
        credential_id: Option<i64>,
        runner: Arc<dyn BrowserFilingRunner>,
        rate_limiter: Arc<CourtFilingRateLimiter>,
    ) -> Self {
        Self {
            actor_user_id,
            credential_id,
            runner,
            rate_limiter,
        }
    }

    async fn execute_submit(
        &self,
        request: &FilingRequest,
        departure: &Departure,
    ) -> Result<FilingSubmissionResult, CourtFilerError> {
        self.rate_limiter
            .try_acquire(&request.court_code, PJE_BROWSER_CHANNEL)?;
        let credential = credentials::resolve_active_for_actor(request.firm_id, self.actor_user_id, self.credential_id)
            .await
            .map_err(|_| CourtFilerError::validation("missing_active_credential"))?;
        let auth = self.prepare_auth(request, &credential).await?;
        let step_input = BrowserFilingInput {
            firm_id: request.firm_id,
            package_id: request.package_id,
            cnj_digits: request.cnj_digits.clone(),
            court_code: request.court_code.clone(),
            petition_kind: request.petition_kind.clone(),
            confirmation_sha256: request.confirmation_sha256.clone(),
            auth,
        };
        departure.hold_claim().await?;
        departure.mark_left()?;
        let outcome = self.runner.execute(step_input).await.map_err(map_browser_error)?;
        map_browser_outcome(outcome)
    }

    async fn prepare_auth(
        &self,
        request: &FilingRequest,
        credential: &FilingCredential,
    ) -> Result<BrowserAuthMaterial, CourtFilerError> {
        let material = match credential.kind.as_str() {
            KIND_CLOUD_A3 => {
                let ref_enc = credential
                    .cloud_credential_ref_encrypted
                    .as_ref()
                    .ok_or_else(|| CourtFilerError::validation("missing_cloud_credential_ref"))?;
                BrowserAuthMaterial::CloudA3 {
                    provider: credential.provider.clone(),
                    credential_ref: SecretBytes::from_string(ref_enc.as_str().to_string()),
                }
            }
            KIND_A1_PFX => match credentials::decrypt_a1_material(credential) {
                Ok((pfx, pin)) => BrowserAuthMaterial::A1Pfx { pfx, pin },
                Err(_) => {
                    self.log_rpa_usage(request, credential.id, OUTCOME_ERROR).await?;
                    return Err(CourtFilerError::failure("credential_decrypt_failed", false));
                }
            },
            _ => return Err(CourtFilerError::validation("unsupported_credential_kind")),
        };
        self.log_rpa_usage(request, credential.id, OUTCOME_OK).await?;
        Ok(material)
    }

    async fn log_rpa_usage(
        &self,
        request: &FilingRequest,
        credential_id: i64,
        outcome: &str,
    ) -> Result<(), CourtFilerError> {
        credentials::append_usage_log(
            request.firm_id,
            Some(credential_id),
            Some(self.actor_user_id),
            Some(request.package_id),
            ACTION_RPA_AUTH,
            outcome,
            Some(&request.court_code),
        )
        .await
        .map_err(|_| CourtFilerError::failure("audit_log_failed", false))
    }
}

impl CourtFiler for PjeBrowserCourtFiler {
    fn channel(&self) -> &'static str {
        PJE_BROWSER_CHANNEL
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

/// Strict CAPTCHA & block guardrail (ADR 0079 §3.4): never solve or retry; always hand off to Assisted Filing.
fn map_browser_outcome(outcome: BrowserFilingOutcome) -> Result<FilingSubmissionResult, CourtFilerError> {
    match outcome {
        BrowserFilingOutcome::Submitted {
            protocol_number,
            filed_at,
            receipt_pdf,
            external_reference,
            evidence_screenshots,
        } => Ok(FilingSubmissionResult {
            protocol_number,
            filed_at,
            receipt_bytes: receipt_pdf,
            receipt_mime: "application/pdf".to_string(),
            external_reference,
            evidence_screenshots,
        }),
        BrowserFilingOutcome::CaptchaDetected | BrowserFilingOutcome::CourtBlocked => {
            Err(CourtFilerError::handoff("captcha_or_block"))
        }
    }
}

/// Anything unclear after submission becomes `handoff_required`, never a retry (#436).
fn map_browser_error(err: BrowserFilingError) -> CourtFilerError {
    match err {
        BrowserFilingError::Disabled => CourtFilerError::validation("channel_disabled"),
        BrowserFilingError::TimeoutAfterSubmit => CourtFilerError::handoff("timeout_after_submit"),
        BrowserFilingError::PortalError(code) => CourtFilerError::handoff(code),
    }
}
