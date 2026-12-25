//! Brazilian NFS-e issuance service, per-firm routing, firm e-CNPJ A1 custody, Sefin Nacional provider,
//! and DANFSe HTML renderer (#439, ADR 0086).

pub mod client_details;
pub mod contract;
pub mod custody;
mod custody_store;
pub mod danfse;
pub mod errors;
pub mod fake;
mod fee_notice;
pub(crate) mod fee_rules;
pub mod fee_split;
mod fixed_iss;
pub mod issuance;
mod issuance_actions;
mod issuance_cancel;
mod issuance_cancel_request;
mod issuance_checks;
mod issuance_close;
mod issuance_conflict;
mod issuance_finalize;
mod issuance_found;
mod issuance_found_place;
mod issuance_history;
mod issuance_locks;
mod issuance_mirror;
mod issuance_payload;
mod issuance_queries;
mod issuance_store;
mod issuance_unsettled;
pub mod lifecycle;
pub mod national_fields;
mod national_lines;
mod national_rules;
mod note_answers;
pub mod note_verify;
pub mod preview;
mod preview_amounts;
mod preview_docs;
pub mod provider;
pub mod routing;
pub mod sao_paulo;
pub mod sefin;
mod sefin_reply;
pub mod settings;
mod settings_store;
mod settings_validation;
mod state_notes;
mod tax_checks;
mod tax_id_mask;
pub mod tax_rates;
mod tax_rules;
mod tax_start;
mod wire;
pub mod xml;
mod xml_dps;
mod xml_text;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

pub use client_details::{ClientAddress, ClientDetails, client_address, export_client_details, save_client_details};
pub(crate) use client_details::{record_client_update, save_address_tx, update_client_details_tx};
pub use contract::{
    ClientQuestions, ComparedAmounts, EmissionCheck, ExpectedNoteIdentity, NoteDoubt, PreviewLine, PrintableSource,
    ProviderTexts, SettingsIssue, SplitAuthor, StateText, WithheldTaxes,
};
pub use custody::{
    EnrollFirmCertInput, FirmCertificateSummary, MAX_FIRM_PFX_BYTES, active_certificate_summary, enroll_firm_ecnpj,
    list_firm_certificates, revoke_firm_certificate, set_firm_cert_custody,
};
pub use danfse::{DanfseView, build_danfse_pdf_document};
pub use errors::PlainRejection;
pub use fake::FakeNfseProvider;
pub use fee_notice::{FeeTaxNotice, fee_tax_notice};
pub use fee_split::{FeeSplit, SplitRules, split_fee};
pub use fixed_iss::{FixedIssForm, FixedIssLesson, FixedIssQuestion, FixedIssRecord, LotAnswer};
pub use issuance::{PreviewConfirmation, issue_for_invoice};
pub use issuance_actions::{reconcile_uncertain, reconcile_uncertain_for};
pub use issuance_cancel_request::{CancellationOutcome, cancel_authorized, request_cancellation};
pub use issuance_close::{AttemptRef, ClosedAttempt, close_attempt, discard_prepared};
pub use issuance_conflict::resolve_identity_conflict;
pub use issuance_mirror::record_issue_date;
pub use lifecycle::{
    ManualRecord, SeenNote, end_with_manual_record_tx, ensure_invoice_cancellable_tx, ensure_manual_nsfe_allowed_tx,
    pseudonymize_member_in, rotate_encrypted_fields, scrub_contact_on_erasure,
};
pub use national_fields::{ApproximateTaxes, GovernmentPurchase, NationalFields, PublicSale};
pub use note_answers::{NoteAnswers, NoteQuestions, ServiceDateQuestion};
pub use preview::{
    NfseDocumentSummary, NfsePreview, authorized_xml_for_invoice, latest_documents_by_invoice,
    latest_test_documents_by_invoice, preview_for_invoice, preview_with_answers, printable_document_for_invoice,
};
pub use provider::{
    AuthorizedNote, CancelNfseOutcome, EmitDpsOutcome, NfseEmissionPayload, NfseEnvironment, NfseProvider,
    NfseTransportError, QueryCancellationOutcome, QueryDpsOutcome, TestModeCapability,
};
pub use routing::{
    IBGE_SAO_PAULO, MunicipalityConvenio, NfseProviderKind, ProviderRoute, ProviderRoutingInput, resolve_provider,
};
pub use sao_paulo::SaoPauloNfseProvider;
pub use sefin::SefinNacionalProvider;
pub(crate) use settings::iss_rate_refusal;
pub use settings::{FirmNfseSettings, MunicipalTaxSettings, UpdateNfseSettingsInput, get_settings, save_settings};
pub(crate) use settings_store::load_settings_tx;
pub use tax_rules::{TaxRules, TaxRulesInput};
pub use tax_start::{TaxStart, TaxStartOverride, tax_start};

/// `SaoPauloNfseProvider` is built. Real notes still wait for `NFSE_PRODUCTION_RELEASED`.
pub const SAO_PAULO_PROVIDER_AVAILABLE: bool = true;

/// Real notes stay off for every firm until the follow-ups in issue #459 are done. A reviewed change
/// flips this, never a setting; `Homologacao` is not affected.
pub const NFSE_PRODUCTION_RELEASED: bool = false;

pub const PRODUCTION_NOT_RELEASED_MESSAGE: &str =
    "A emissão em Produção ainda não está liberada no ActaZ. Use o ambiente de Homologação (sem valor fiscal).";

/// True when `firm_id` may work in `producao`: after the release, or with an offline test provider.
pub fn production_released(firm_id: i64) -> bool {
    NFSE_PRODUCTION_RELEASED
        || provider_overrides()
            .read()
            .is_ok_and(|guard| guard.contains_key(&firm_id))
}

fn provider_overrides() -> &'static RwLock<HashMap<i64, Arc<dyn NfseProvider>>> {
    static OVERRIDES: OnceLock<RwLock<HashMap<i64, Arc<dyn NfseProvider>>>> = OnceLock::new();
    OVERRIDES.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Resolves the `NfseProvider` instance for `firm_id` according to its resolved `NfseProviderKind`
/// (or a per-firm test override in offline tests).
pub fn resolve_provider_instance(firm_id: i64, kind: NfseProviderKind) -> Option<Arc<dyn NfseProvider>> {
    if let Ok(guard) = provider_overrides().read()
        && let Some(provider) = guard.get(&firm_id)
    {
        return Some(Arc::clone(provider));
    }
    match kind {
        NfseProviderKind::SefinNacional => Some(Arc::new(SefinNacionalProvider::new())),
        NfseProviderKind::SaoPaulo => Some(Arc::new(SaoPauloNfseProvider::new())),
    }
}

/// Resolves the `NfseProvider` matching a stored `nfse_documents.provider` code (M2).
pub fn resolve_provider_by_code(firm_id: i64, provider_code: &str) -> Option<Arc<dyn NfseProvider>> {
    if let Ok(guard) = provider_overrides().read()
        && let Some(provider) = guard.get(&firm_id)
    {
        return Some(Arc::clone(provider));
    }
    match provider_code {
        "sefin_nacional" => Some(Arc::new(SefinNacionalProvider::new())),
        "sao_paulo" => Some(Arc::new(SaoPauloNfseProvider::new())),
        _ => None,
    }
}

/// Installs a per-firm test `NfseProvider` override and removes it automatically on drop.
pub struct ProviderOverrideGuard {
    firm_id: i64,
}

impl Drop for ProviderOverrideGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = provider_overrides().write() {
            guard.remove(&self.firm_id);
        }
    }
}

pub fn install_test_provider_for_firm(firm_id: i64, provider: Arc<dyn NfseProvider>) -> ProviderOverrideGuard {
    if let Ok(mut guard) = provider_overrides().write() {
        guard.insert(firm_id, provider);
    }
    ProviderOverrideGuard { firm_id }
}
