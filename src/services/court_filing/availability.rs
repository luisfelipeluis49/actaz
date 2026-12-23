//! Single source of truth for whether an automated court-filing channel can really run (#436, #457, ADR 0079).
//!
//! Every UI offer and every server-side check before a package enters `submitting` goes through
//! `runnable_channels_for_package` / `evaluate_target_availability`. A channel is runnable only when:
//! 1. The court uses PJe and the petition kind is supported (`peticao_inicial` is refused until `dadosBasicos` is built),
//! 2. The case has a known instance matching a court endpoint entry (and is not on appeal without a matching endpoint),
//! 3. Feature switch on + live implementation present (browser RPA is never offered) + endpoint verified & homologated,
//! 4. Valid active credential owned by the confirming lawyer whose signer/auth is implemented and firm-authorized.

use laravel::time::Timestamp;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{KIND_A1_PFX, KIND_CLOUD_A3};
use crate::models::{FilingCredential, FilingPackage, Firm, LegalCase};
use crate::services::court_filing::credentials;
use crate::services::court_filing::mni_endpoints::{
    CourtInstance, mni_endpoint_entry_for_instance, verified_mni_endpoint_for_court,
    verified_mni_endpoint_for_court_instance,
};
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

#[derive(Clone, Copy, Debug)]
pub struct FilingTarget<'a> {
    pub court_code: &'a str,
    pub court_system: &'a str,
    pub petition_kind: &'a str,
    pub case_instance: Option<&'a str>,
    pub case_phase: Option<&'a str>,
}

impl<'a> FilingTarget<'a> {
    pub fn from_package_and_case(package: &'a FilingPackage, legal_case: &'a LegalCase) -> Self {
        Self {
            court_code: &package.court_code,
            court_system: &package.court_system,
            petition_kind: &package.petition_kind,
            case_instance: legal_case.instance.as_deref(),
            case_phase: legal_case.phase.as_deref(),
        }
    }
}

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

    pub fn for_runtime_instance(court_code: &str, instance: CourtInstance, firm: &Firm) -> Self {
        let mut caps = Self::for_runtime(court_code, firm);
        caps.mni_endpoint_verified = verified_mni_endpoint_for_court_instance(court_code, instance).is_some();
        caps
    }
}

/// Injectable source of runtime channel capabilities so HTTP tests can exercise the
/// credential and target gates without relaxing production defaults.
pub trait ChannelCapabilitySource: Send + Sync {
    fn capabilities(&self, court_code: &str, firm: &Firm) -> ChannelCapabilities;

    fn capabilities_for_instance(
        &self,
        court_code: &str,
        _instance: CourtInstance,
        firm: &Firm,
    ) -> ChannelCapabilities {
        self.capabilities(court_code, firm)
    }
}

/// Production capability source reading runtime switches, implementation flags, and verified endpoints.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuntimeChannelCapabilities;

impl ChannelCapabilitySource for RuntimeChannelCapabilities {
    fn capabilities(&self, court_code: &str, firm: &Firm) -> ChannelCapabilities {
        ChannelCapabilities::for_runtime(court_code, firm)
    }

    fn capabilities_for_instance(&self, court_code: &str, instance: CourtInstance, firm: &Firm) -> ChannelCapabilities {
        ChannelCapabilities::for_runtime_instance(court_code, instance, firm)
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

/// Evaluates channel availability for a concrete filing package and legal case (including
/// `petition_kind`, case `instance`, and `phase`) using an injected `ChannelCapabilitySource`.
pub async fn runnable_channels_for_package(
    target: &FilingTarget<'_>,
    firm: &Firm,
    user_id: i64,
    source: &dyn ChannelCapabilitySource,
) -> laravel::Result<ChannelAvailability> {
    let active = credentials::list_active_for_actor(firm.id, user_id).await?;
    let parsed_instance = CourtInstance::parse(target.case_instance);
    let instance_entry_exists =
        parsed_instance.is_some_and(|inst| mni_endpoint_entry_for_instance(target.court_code, inst).is_some());
    let caps = match parsed_instance {
        Some(inst) => source.capabilities_for_instance(target.court_code, inst, firm),
        None => source.capabilities(target.court_code, firm),
    };
    Ok(evaluate_target_availability(
        target,
        &caps,
        instance_entry_exists,
        active,
        laravel::now().timestamp(),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelGateSummary {
    pub channels: Vec<&'static str>,
    pub unavailable_reason: Option<&'static str>,
}

/// Pure package-aware channel-availability decision shared by UI rendering, server admission, and tests.
pub fn evaluate_target_availability(
    target: &FilingTarget<'_>,
    caps: &ChannelCapabilities,
    instance_entry_exists: bool,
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
    let blocker = target_blocker(target, instance_entry_exists).or_else(|| {
        mni_blocker(
            target.court_system,
            caps,
            !runnable_credentials.is_empty(),
            has_active_cloud_a3,
        )
    });
    let channels = if blocker.is_none() {
        vec![PJE_MNI_CHANNEL]
    } else {
        Vec::new()
    };
    ChannelAvailability {
        channels,
        runnable_credentials,
        unavailable_reason: blocker,
        cloud_a3_available: caps.cloud_a3_available,
    }
}

/// Pure channel-availability decision for runtime/credential gates without package-specific checks.
pub fn evaluate_availability(
    court_system: &str,
    caps: &ChannelCapabilities,
    active_credentials: Vec<FilingCredential>,
    now: Timestamp,
) -> ChannelAvailability {
    let target = FilingTarget {
        court_code: "",
        court_system,
        petition_kind: "manifestacao",
        case_instance: Some("first"),
        case_phase: Some("knowledge"),
    };
    evaluate_target_availability(&target, caps, true, active_credentials, now)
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

fn target_blocker(target: &FilingTarget<'_>, instance_entry_exists: bool) -> Option<&'static str> {
    if !is_pje_court_system(target.court_system) {
        return Some("court_not_pje");
    }
    if target.petition_kind == "peticao_inicial" {
        return Some("initial_petition_unsupported");
    }
    let Some(instance) = CourtInstance::parse(target.case_instance) else {
        return Some("instance_unknown");
    };
    let on_appeal = target.case_phase.map(str::trim) == Some("appeal");
    if on_appeal && instance == CourtInstance::First {
        return Some("case_on_appeal");
    }
    if !instance_entry_exists {
        return Some(if on_appeal || instance != CourtInstance::First {
            "case_on_appeal"
        } else {
            "instance_unsupported"
        });
    }
    None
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

const UNAVAILABLE_MESSAGES: &[(&str, &str, &str)] = &[
    (
        "court_not_pje",
        "court_system",
        "Protocolo automático disponível apenas para processos em tribunais PJe.",
    ),
    (
        "initial_petition_unsupported",
        "petition_kind",
        "Petição inicial exige distribuição com dados básicos e ainda não é suportada no protocolo automatizado. Use o Peticionamento Assistido.",
    ),
    (
        "instance_unknown",
        "instance",
        "A instância do processo (1º grau, 2º grau ou tribunal superior) não está informada. Defina a instância ou use o Peticionamento Assistido.",
    ),
    (
        "case_on_appeal",
        "instance",
        "Processo em grau recursal ou sem endpoint MNI homologado para esta instância. Use o Peticionamento Assistido.",
    ),
    (
        "instance_unsupported",
        "instance",
        "Este tribunal não possui endpoint MNI configurado para a instância deste processo. Use o Peticionamento Assistido.",
    ),
    (
        "mni_not_implemented",
        "channel",
        "O canal PJe MNI ainda não possui transporte ativo neste ambiente. Use o Peticionamento Assistido.",
    ),
    (
        "channel_disabled",
        "channel",
        "O canal PJe MNI não está habilitado neste ambiente. Use o Peticionamento Assistido.",
    ),
    (
        "endpoint_unverified",
        "channel",
        "Este tribunal ainda não possui endpoint MNI verificado e homologado. Use o Peticionamento Assistido.",
    ),
    (
        "cloud_a3_unavailable",
        "credential_id",
        "Certificado A3 em nuvem ainda não está disponível porque exige conta em provedor credenciado.",
    ),
];

fn unavailable_validation_error(reason: Option<&'static str>) -> laravel::Error {
    if let Some(code) = reason
        && let Some((_, field, msg)) = UNAVAILABLE_MESSAGES.iter().find(|(k, _, _)| *k == code)
    {
        return invalid(field, msg);
    }
    invalid(
        "credential_id",
        "Nenhum certificado válido disponível para protocolo automatizado. Use o Peticionamento Assistido.",
    )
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
        assert_eq!(
            evaluate_gates("pje", &all_on(), true, true).channels,
            vec![PJE_MNI_CHANNEL]
        );
        assert_eq!(
            evaluate_gates("esaj", &all_on(), true, false).unavailable_reason,
            Some("court_not_pje")
        );
        let mut caps = all_on();
        caps.mni_implemented = false;
        assert_eq!(
            evaluate_gates("pje", &caps, true, false).unavailable_reason,
            Some("mni_not_implemented")
        );
        caps = all_on();
        caps.mni_switch_on = false;
        assert_eq!(
            evaluate_gates("pje", &caps, true, false).unavailable_reason,
            Some("channel_disabled")
        );
        caps = all_on();
        caps.mni_endpoint_verified = false;
        assert_eq!(
            evaluate_gates("pje", &caps, true, false).unavailable_reason,
            Some("endpoint_unverified")
        );
    }

    #[test]
    fn refuses_initial_petition_unknown_instance_and_appeal_before_send() {
        let cases = [
            (
                "peticao_inicial",
                Some("first"),
                Some("knowledge"),
                true,
                "initial_petition_unsupported",
            ),
            ("manifestacao", None, Some("knowledge"), true, "instance_unknown"),
            ("recurso", Some("first"), Some("appeal"), true, "case_on_appeal"),
            ("recurso", Some("second"), Some("appeal"), false, "case_on_appeal"),
        ];
        for (petition_kind, case_instance, case_phase, has_entry, expected) in cases {
            let target = FilingTarget {
                court_code: "5.02",
                court_system: "pje",
                petition_kind,
                case_instance,
                case_phase,
            };
            assert_eq!(target_blocker(&target, has_entry), Some(expected));
        }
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
