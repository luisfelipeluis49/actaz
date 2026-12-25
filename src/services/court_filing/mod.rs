//! Assisted and automated court-filing foundation (#212, ADR 0079).
//!
//! All filing channels (manual assisted filing today, MNI/RPA adapters in #359) share the
//! `CourtFiler` trait, deterministic pre-flight checklist, mandatory human confirmation,
//! and Vault / `FilingProof` receipt persistence.

use std::future::Future;
use std::pin::Pin;

use laravel::db;
use laravel::time::Timestamp;

pub mod availability;
pub mod checklist;
pub mod cloud_a3;
pub mod credentials;
pub mod departure;
pub mod fake;
mod filer_source;
pub mod manual;
mod mni_address_book;
pub mod mni_cert;
pub mod mni_contract;
pub mod mni_endpoints;
mod mni_gzip;
pub mod mni_homologation;
mod mni_homologation_quota;
mod mni_large_sends;
mod mni_last_check;
mod mni_mtom;
pub mod mni_reply;
mod mni_salvage;
pub mod mni_schema;
pub mod mni_send;
pub mod mni_transport;
pub mod mni_vault;
pub mod pje_browser;
pub mod pje_mni;
pub mod rate_limiter;
pub mod reseal;
pub mod rotation;
pub mod workflow;
mod workflow_attempts;
mod workflow_claim;
mod workflow_court_check;
mod workflow_detached;
mod workflow_entry;
mod workflow_errors;
mod workflow_guards;
mod workflow_helpers;
mod workflow_outcome;
mod workflow_protocol;
mod workflow_receipt;
pub mod workflow_recovery;
mod workflow_storage;
mod workflow_submit;
mod workflow_unsaved;

pub use availability::{
    CLOUD_A3_AVAILABLE, ChannelAvailability, ChannelCapabilities, ChannelCapabilitySource, FilingTarget,
    PJE_BROWSER_IMPLEMENTED, PJE_MNI_IMPLEMENTED, RuntimeChannelCapabilities, ensure_channel_runnable,
    ensure_credential_runnable, evaluate_availability, evaluate_target_availability, is_pje_court_system,
    runnable_channels_for, runnable_channels_for_package, runnable_channels_with_caps,
};
pub use cloud_a3::{CloudA3Error, CloudA3Signer, DisabledCloudA3Signer, FakeCloudA3Signer, SignedHash};
pub use departure::{Departure, PREPARATION_TIMEOUT_SECS};
pub use fake::FakeCourtFiler;
pub use filer_source::{AutomatedFilerSource, LiveFilerSource};
pub use manual::ManualCourtFiler;
pub use mni_address_book::MniAddressBook;
pub use mni_cert::{
    DetachedDocumentSignature, FakeMniCertificateProvider, IcpBrasilA1CertificateProvider, MniCertificateProvider,
    SignedA1Batch,
};
pub use mni_endpoints::{
    CourtInstance, MniEndpointEntry, MniEnvironment, MniHomologationEndpointEntry, PJE_MNI_ENDPOINTS,
    PJE_MNI_HOMOLOGATION_ENDPOINTS, all_homologation_endpoints, all_mni_endpoints, is_allowlisted_endpoint,
    is_allowlisted_homologation_endpoint, mni_endpoint_entry, mni_endpoint_entry_for_instance, mni_endpoint_for_court,
    mni_endpoint_for_court_instance, pje_mni_homologation_enabled, verified_homologation_endpoint_for_court_instance,
    verified_mni_endpoint_for_court, verified_mni_endpoint_for_court_instance,
};
pub use mni_homologation::{
    HomologationProbeInput, HomologationProbeOutcome, run_homologation_probe, run_homologation_probe_on,
    run_homologation_probe_with_transport, synthetic_homologation_cnj,
};
pub use mni_homologation_quota::{MAX_PROBES_PER_COURT_DAY, MAX_PROBES_PER_FIRM_COURT_DAY};
pub use mni_schema::{
    MNI_SOAP_ACTION, MniDocumentPayload, MniManifestacaoRequest, NS_XOP, build_entregar_manifestacao_soap,
    format_mni_datetime, parse_entregar_manifestacao_http_reply, parse_entregar_manifestacao_reply, parse_mni_datetime,
    tpu_document_code,
};
pub use mni_send::{
    FakeMniTransport, MniClientAuth, MniResponse, MniTransport, MniTransportError, PreparedMniSend, RecordedMniCall,
    map_transport_error,
};
pub use mni_transport::{LiveMniTransport, LoopbackTlsTestConfig, MAX_MNI_RESPONSE_BYTES};
pub use pje_browser::{
    BrowserAuthMaterial, BrowserFilingError, BrowserFilingInput, BrowserFilingOutcome, BrowserFilingRunner,
    FakeBrowserFilingRunner, LiveBrowserFilingRunner, PJE_BROWSER_CHANNEL, PjeBrowserCourtFiler, pje_rpa_enabled,
};
pub use pje_mni::{PJE_MNI_CHANNEL, PjeMniCourtFiler, pje_mni_enabled};
pub use rate_limiter::{Clock, CourtFilingRateLimiter, FakeClock, SystemClock, shared_rate_limiter};
pub use reseal::reseal_for_case;
pub use rotation::rotate_encrypted_fields;
pub use workflow::{
    AttachDocumentInput, CreatePackageInput, RECEIPT_STORAGE_TIMEOUT_SECS, ReceiptStorage, SUBMIT_TIMEOUT_SECS,
    SubmitLimits, SubmitOutcome, UnsavedAnswer, VaultReceiptStorage, attach_document, cancel_package, confirm_package,
    court_time_for, court_time_of, create_package, double_check_package, other_court_numbers, recover_unsaved_answers,
    remove_attachment, run_preflight, submit_filing, submit_filing_detached, submit_filing_detached_with_storage,
    submit_filing_with_limits, submit_filing_with_storage, submit_filing_with_timeout,
};
pub use workflow_detached::{await_detached_outcome, spawn_disconnect_safe_with_mode};
pub use workflow_recovery::{
    STALE_SUBMITTING_MINUTES, UnresolvedCaseHandoff, find_unresolved_case_handoff, record_handoff_court_check,
    record_handoff_court_check_with_reason, recover_stale_submitting_packages,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct FilingAttachmentSpec {
    pub vault_document_id: i64,
    pub position: i32,
    pub role: String,
    pub label: String,
    pub is_sealed: bool,
    pub confidentiality_level: String,
    pub document_sha256: String,
    pub size_bytes: i64,
    pub mime_type: String,
}

#[derive(Clone, Debug)]
pub struct ManualReceiptInput {
    pub protocol_number: String,
    pub filed_at: Timestamp,
    pub receipt_bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct FilingRequest {
    pub firm_id: i64,
    pub package_id: i64,
    pub legal_case_id: i64,
    pub case_is_sealed: bool,
    pub case_confidentiality_level: String,
    pub case_instance: Option<String>,
    pub case_phase: Option<String>,
    pub cnj_digits: String,
    pub court_code: String,
    pub court_system: String,
    pub petition_kind: String,
    pub confirmation_sha256: String,
    pub confirmed_by_user_id: i64,
    pub attachments: Vec<FilingAttachmentSpec>,
    pub manual_receipt: Option<ManualReceiptInput>,
}

#[derive(Clone, Debug)]
pub struct FilingSubmissionResult {
    pub protocol_number: String,
    pub filed_at: Timestamp,
    pub receipt_bytes: Vec<u8>,
    pub receipt_mime: String,
    pub external_reference: Option<String>,
    pub evidence_screenshots: Vec<Vec<u8>>,
}

/// Sanitized error returned by a `CourtFiler`. Never contains URLs, secrets, credentials, or sealed text.
/// Carries `protocol_number` whenever the court returned a readable protocol alongside an error/handoff (#457).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourtFilerError {
    pub code: &'static str,
    pub handoff_required: bool,
    pub retryable: bool,
    pub protocol_number: Option<String>,
    pub protocol_unconfirmed: bool,
    pub secondary_protocol: Option<String>,
    pub court_message: Option<String>,
    /// The court's date and time for `protocol_number`.
    pub filed_at: Option<Timestamp>,
}

impl CourtFilerError {
    pub const fn validation(code: &'static str) -> Self {
        Self {
            code,
            handoff_required: false,
            retryable: false,
            protocol_number: None,
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    }

    pub const fn handoff(code: &'static str) -> Self {
        Self {
            code,
            handoff_required: true,
            retryable: false,
            protocol_number: None,
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    }

    pub fn handoff_with_protocol(
        code: &'static str,
        protocol_number: String,
        protocol_unconfirmed: bool,
        secondary_protocol: Option<String>,
    ) -> Self {
        Self {
            code,
            handoff_required: true,
            retryable: false,
            protocol_number: Some(protocol_number),
            protocol_unconfirmed,
            secondary_protocol,
            court_message: None,
            filed_at: None,
        }
    }

    pub const fn failure(code: &'static str, retryable: bool) -> Self {
        Self {
            code,
            handoff_required: false,
            retryable,
            protocol_number: None,
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    }

    pub fn with_court_message(mut self, court_message: Option<String>) -> Self {
        self.court_message = court_message;
        self
    }

    pub fn with_filed_at(mut self, filed_at: Option<Timestamp>) -> Self {
        self.filed_at = filed_at;
        self
    }
}

pub trait CourtFiler: Send + Sync {
    fn channel(&self) -> &'static str;

    fn credential_id(&self) -> Option<i64> {
        None
    }

    fn submit<'a>(
        &'a self,
        request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>>;

    /// `submit` for a filer that marks on `departure` when the request leaves. Without its own version the request
    /// counts as gone from the start, so a silent filer never reads as "nothing was sent".
    fn submit_tracked<'a>(
        &'a self,
        request: &'a FilingRequest,
        departure: &'a Departure,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        match departure.mark_left() {
            Ok(()) => self.submit(request),
            Err(err) => Box::pin(async move { Err(err) }),
        }
    }
}

/// Clears user foreign keys on filing packages/attempts, purges personal credentials,
/// and pseudonymizes `certificate_usage_logs` when a firm member is removed.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE filing_packages
         SET created_by_user_id = CASE WHEN created_by_user_id = {user_id} THEN NULL ELSE created_by_user_id END,
             confirmed_by_user_id = CASE WHEN confirmed_by_user_id = {user_id} THEN NULL ELSE confirmed_by_user_id END,
             double_checked_by_user_id = CASE WHEN double_checked_by_user_id = {user_id} THEN NULL ELSE double_checked_by_user_id END,
             filed_by_user_id = CASE WHEN filed_by_user_id = {user_id} THEN NULL ELSE filed_by_user_id END,
             court_checked_by_user_id = CASE WHEN court_checked_by_user_id = {user_id} THEN NULL ELSE court_checked_by_user_id END,
             updated_at = NOW()
         WHERE firm_id = {firm_id}
           AND (created_by_user_id = {user_id} OR confirmed_by_user_id = {user_id}
                OR double_checked_by_user_id = {user_id} OR filed_by_user_id = {user_id}
                OR court_checked_by_user_id = {user_id})"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE filing_attempts SET actor_user_id = NULL
         WHERE firm_id = {firm_id} AND actor_user_id = {user_id}"
    )
    .update()
    .await?;

    credentials::purge_and_pseudonymize_member(firm_id, user_id, pseudonym).await?;
    Ok(())
}
