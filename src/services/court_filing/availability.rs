//! Single source of truth for whether an automated court-filing channel can really run (#436, ADR 0079).
//!
//! Every UI offer and every server-side check before a package enters `submitting` goes through
//! `runnable_channels_for` / `evaluate_availability`. A channel is runnable only when all four
//! gates pass:
//! 1. Feature switch on,
//! 2. Live implementation present (the browser RPA runner is not built and is never offered),
//! 3. Verified & homologated endpoint for the target CNJ court code,
//! 4. Valid active credential owned by the confirming lawyer whose signer/auth is implemented.

use laravel::time::Timestamp;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{KIND_A1_PFX, KIND_CLOUD_A3};
use crate::models::{FilingCredential, Firm};
use crate::services::court_filing::credentials;
use crate::services::court_filing::mni_endpoints::verified_mni_endpoint_for_court;
use crate::services::court_filing::pje_browser::PJE_BROWSER_CHANNEL;
use crate::services::court_filing::pje_mni::{PJE_MNI_CHANNEL, pje_mni_enabled};

/// Cloud A3 (`signHash` via BirdID/VIDaaS/SafeID) is not available yet: requires a provider account.
pub const CLOUD_A3_AVAILABLE: bool = false;

/// Controlled browser RPA (`pje_browser`) has no runner implementation and is never offered.
pub const PJE_BROWSER_IMPLEMENTED: bool = false;

/// MNI 2.2.2 SOAP serializer, Vault byte loader, HTTPS transport, and shared ICP-Brasil A1
/// certificate mTLS + CMS signer (`services::certificates`) are implemented (#436).
/// Courts remain off by default until each endpoint is verified & homologated (`mni_endpoints`).
pub const PJE_MNI_IMPLEMENTED: bool = true;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelCapabilities {
    pub mni_switch_on: bool,
    pub mni_implemented: bool,
    pub mni_endpoint_verified: bool,
    pub cloud_a3_available: bool,
    pub browser_implemented: bool,
    pub firm_a1_custody_enabled: bool,
}

impl ChannelCapabilities {
    pub fn for_runtime(court_code: &str, firm: &Firm) -> Self {
        Self {
            mni_switch_on: pje_mni_enabled(),
            mni_implemented: PJE_MNI_IMPLEMENTED,
            mni_endpoint_verified: verified_mni_endpoint_for_court(court_code).is_some(),
            cloud_a3_available: CLOUD_A3_AVAILABLE,
            browser_implemented: PJE_BROWSER_IMPLEMENTED,
            firm_a1_custody_enabled: firm.court_filing_a1_custody_enabled,
        }
    }
}

/// Injectable source of runtime channel capabilities so HTTP tests can exercise the
/// credential gate without relaxing production defaults.
pub trait ChannelCapabilitySource: Send + Sync {
    fn capabilities(&self, court_code: &str, firm: &Firm) -> ChannelCapabilities;
}

/// Production capability source reading runtime switches, implementation flags, and verified endpoints.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuntimeChannelCapabilities;

impl ChannelCapabilitySource for RuntimeChannelCapabilities {
    fn capabilities(&self, court_code: &str, firm: &Firm) -> ChannelCapabilities {
        ChannelCapabilities::for_runtime(court_code, firm)
    }
}

#[derive(Clone, Debug)]
pub struct ChannelAvailability {
    pub channels: Vec<&'static str>,
    pub runnable_credentials: Vec<FilingCredential>,
    pub unavailable_reason: Option<&'static str>,
    pub cloud_a3_available: bool,
}

pub fn is_pje_court_system(court_system: &str) -> bool {
    matches!(court_system, "pje" | "pje_mni")
}

/// Evaluates which automated channels can really run for `(court_code, court_system, firm, user_id)`.
pub async fn runnable_channels_for(
    court_code: &str,
    court_system: &str,
    firm: &Firm,
    user_id: i64,
) -> laravel::Result<ChannelAvailability> {
    runnable_channels_with_caps(court_code, court_system, firm, user_id, &RuntimeChannelCapabilities).await
}

/// Evaluates channel availability using an injected `ChannelCapabilitySource`.
pub async fn runnable_channels_with_caps(
    court_code: &str,
    court_system: &str,
    firm: &Firm,
    user_id: i64,
    source: &dyn ChannelCapabilitySource,
) -> laravel::Result<ChannelAvailability> {
    let active = credentials::list_active_for_actor(firm.id, user_id).await?;
    let caps = source.capabilities(court_code, firm);
    Ok(evaluate_availability(
        court_system,
        &caps,
        active,
        laravel::now().timestamp(),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelGateSummary {
    pub channels: Vec<&'static str>,
    pub unavailable_reason: Option<&'static str>,
}

/// Pure channel-availability decision shared by UI rendering, server admission, and unit tests.
pub fn evaluate_availability(
    court_system: &str,
    caps: &ChannelCapabilities,
    active_credentials: Vec<FilingCredential>,
    now: Timestamp,
) -> ChannelAvailability {
    let has_active_cloud_a3 = active_credentials
        .iter()
        .any(|c| c.kind == KIND_CLOUD_A3 && c.is_usable_at(now));
    let runnable_credentials: Vec<FilingCredential> = active_credentials
        .into_iter()
        .filter(|c| is_credential_runnable(c, caps, now))
        .collect();
    let gate = evaluate_gates(
        court_system,
        caps,
        !runnable_credentials.is_empty(),
        has_active_cloud_a3,
    );

    ChannelAvailability {
        channels: gate.channels,
        runnable_credentials,
        unavailable_reason: gate.unavailable_reason,
        cloud_a3_available: caps.cloud_a3_available,
    }
}

pub fn evaluate_gates(
    court_system: &str,
    caps: &ChannelCapabilities,
    has_runnable_credential: bool,
    has_active_cloud_a3: bool,
) -> ChannelGateSummary {
    if let Some(reason) = mni_blocker(court_system, caps, has_runnable_credential, has_active_cloud_a3) {
        return ChannelGateSummary {
            channels: Vec::new(),
            unavailable_reason: Some(reason),
        };
    }
    ChannelGateSummary {
        channels: vec![PJE_MNI_CHANNEL],
        unavailable_reason: None,
    }
}

/// Refuses any channel that cannot really run, before a package ever enters `submitting`.
pub fn ensure_channel_runnable(availability: &ChannelAvailability, channel: &str) -> laravel::Result<&'static str> {
    if channel == PJE_BROWSER_CHANNEL {
        return Err(invalid(
            "channel",
            "O protocolo automatizado por navegador não está disponível. Use o Peticionamento Assistido.",
        ));
    }
    if channel != PJE_MNI_CHANNEL {
        return Err(invalid("channel", "Canal de protocolo automatizado inválido."));
    }
    if availability.channels.contains(&PJE_MNI_CHANNEL) {
        return Ok(PJE_MNI_CHANNEL);
    }
    Err(unavailable_validation_error(availability.unavailable_reason))
}

/// Verifies the requested credential is active, owned by the actor, and usable by an implemented signer.
pub fn ensure_credential_runnable(
    availability: &ChannelAvailability,
    credential: &FilingCredential,
) -> laravel::Result<()> {
    if credential.kind == KIND_CLOUD_A3 && !availability.cloud_a3_available {
        return Err(invalid(
            "credential_id",
            "Certificado A3 em nuvem ainda não está disponível porque exige conta em provedor credenciado.",
        ));
    }
    if availability.runnable_credentials.iter().any(|c| c.id == credential.id) {
        return Ok(());
    }
    Err(invalid(
        "credential_id",
        "O certificado selecionado não pode ser usado para protocolo automatizado neste ambiente.",
    ))
}

fn is_credential_runnable(cred: &FilingCredential, caps: &ChannelCapabilities, now: Timestamp) -> bool {
    if !cred.is_usable_at(now) {
        return false;
    }
    match cred.kind.as_str() {
        KIND_CLOUD_A3 => caps.cloud_a3_available,
        KIND_A1_PFX => caps.firm_a1_custody_enabled,
        _ => false,
    }
}

fn mni_blocker(
    court_system: &str,
    caps: &ChannelCapabilities,
    has_runnable_credential: bool,
    has_active_cloud_a3: bool,
) -> Option<&'static str> {
    if !is_pje_court_system(court_system) {
        return Some("court_not_pje");
    }
    if !caps.mni_implemented {
        return Some("mni_not_implemented");
    }
    if !caps.mni_switch_on {
        return Some("channel_disabled");
    }
    if !caps.mni_endpoint_verified {
        return Some("endpoint_unverified");
    }
    if !has_runnable_credential {
        return Some(if has_active_cloud_a3 && !caps.cloud_a3_available {
            "cloud_a3_unavailable"
        } else {
            "no_runnable_credential"
        });
    }
    None
}

fn unavailable_validation_error(reason: Option<&'static str>) -> laravel::Error {
    match reason {
        Some("court_not_pje") => invalid(
            "court_system",
            "Protocolo automático disponível apenas para processos em tribunais PJe.",
        ),
        Some("mni_not_implemented") => invalid(
            "channel",
            "O canal PJe MNI ainda não possui transporte ativo neste ambiente. Use o Peticionamento Assistido.",
        ),
        Some("channel_disabled") => invalid(
            "channel",
            "O canal PJe MNI não está habilitado neste ambiente. Use o Peticionamento Assistido.",
        ),
        Some("endpoint_unverified") => invalid(
            "channel",
            "Este tribunal ainda não possui endpoint MNI verificado e homologado. Use o Peticionamento Assistido.",
        ),
        Some("cloud_a3_unavailable") => invalid(
            "credential_id",
            "Certificado A3 em nuvem ainda não está disponível porque exige conta em provedor credenciado.",
        ),
        _ => invalid(
            "credential_id",
            "Nenhum certificado válido disponível para protocolo automatizado. Use o Peticionamento Assistido.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_on() -> ChannelCapabilities {
        ChannelCapabilities {
            mni_switch_on: true,
            mni_implemented: true,
            mni_endpoint_verified: true,
            cloud_a3_available: false,
            browser_implemented: false,
            firm_a1_custody_enabled: true,
        }
    }

    #[test]
    fn requires_all_four_gates_for_mni() {
        let ok = evaluate_gates("pje", &all_on(), true, true);
        assert_eq!(ok.channels, vec![PJE_MNI_CHANNEL]);
        assert_eq!(ok.unavailable_reason, None);

        assert_eq!(
            evaluate_gates("esaj", &all_on(), true, false).unavailable_reason,
            Some("court_not_pje")
        );

        let mut no_impl = all_on();
        no_impl.mni_implemented = false;
        assert_eq!(
            evaluate_gates("pje", &no_impl, true, false).unavailable_reason,
            Some("mni_not_implemented")
        );

        let mut switch_off = all_on();
        switch_off.mni_switch_on = false;
        assert_eq!(
            evaluate_gates("pje", &switch_off, true, false).unavailable_reason,
            Some("channel_disabled")
        );

        let mut unverified = all_on();
        unverified.mni_endpoint_verified = false;
        assert_eq!(
            evaluate_gates("pje", &unverified, true, false).unavailable_reason,
            Some("endpoint_unverified")
        );
    }

    #[test]
    fn distinguishes_unavailable_cloud_a3_from_missing_credentials() {
        let only_a3 = evaluate_gates("pje", &all_on(), false, true);
        assert!(only_a3.channels.is_empty());
        assert_eq!(only_a3.unavailable_reason, Some("cloud_a3_unavailable"));

        let none = evaluate_gates("pje", &all_on(), false, false);
        assert!(none.channels.is_empty());
        assert_eq!(none.unavailable_reason, Some("no_runnable_credential"));
    }

    #[test]
    fn browser_channel_is_always_refused() {
        let avail = ChannelAvailability {
            channels: vec![PJE_MNI_CHANNEL],
            runnable_credentials: Vec::new(),
            unavailable_reason: None,
            cloud_a3_available: false,
        };
        assert!(ensure_channel_runnable(&avail, PJE_BROWSER_CHANNEL).is_err());
        assert_eq!(
            ensure_channel_runnable(&avail, PJE_MNI_CHANNEL).unwrap(),
            PJE_MNI_CHANNEL
        );
    }
}
