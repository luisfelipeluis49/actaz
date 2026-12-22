//! Brazilian NFS-e issuance service, per-firm routing, firm e-CNPJ A1 custody, Sefin Nacional provider,
//! and DANFSe HTML renderer (#439, ADR 0086).

pub mod custody;
mod custody_store;
pub mod danfse;
pub mod errors;
pub mod fake;
pub mod issuance;
mod issuance_store;
pub mod lifecycle;
pub mod preview;
pub mod provider;
pub mod routing;
pub mod sefin;
pub mod settings;
pub mod xml;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

pub use custody::{
    EnrollFirmCertInput, FirmCertificateSummary, MAX_FIRM_PFX_BYTES, active_certificate_summary, enroll_firm_ecnpj,
    list_firm_certificates, revoke_firm_certificate, set_firm_cert_custody,
};
pub use danfse::{DanfseView, build_danfse_pdf_document, render_danfse_html};
pub use errors::{PlainRejection, explain_rejection};
pub use fake::FakeNfseProvider;
pub use issuance::{cancel_authorized, issue_for_invoice, reconcile_uncertain};
pub use lifecycle::{
    ensure_invoice_cancellable_tx, ensure_manual_nsfe_allowed_tx, pseudonymize_member_in, rotate_encrypted_fields,
};
pub use preview::{
    NfseDocumentSummary, NfsePreview, authorized_xml_for_invoice, danfse_view_for_invoice, latest_documents_by_invoice,
    preview_for_invoice,
};
pub use provider::{
    AuthorizedNote, CancelNfseOutcome, EmitDpsOutcome, NfseEmissionPayload, NfseEnvironment, NfseProvider,
    NfseTransportError, QueryDpsOutcome, TestModeCapability,
};
pub use routing::{
    IBGE_SAO_PAULO, MunicipalityConvenio, NfseProviderKind, ProviderRoute, ProviderRoutingInput, resolve_provider,
};
pub use sefin::SefinNacionalProvider;
pub use settings::{FirmNfseSettings, UpdateNfseSettingsInput, get_settings, save_settings};

/// Flipped to `true` in PR 3 when `SaoPauloNfseProvider` is implemented behind `NfseProvider`.
pub const SAO_PAULO_PROVIDER_AVAILABLE: bool = false;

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
        NfseProviderKind::SaoPaulo => None,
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
