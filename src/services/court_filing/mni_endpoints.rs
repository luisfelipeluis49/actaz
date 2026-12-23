//! Audited static allowlist of PJe MNI 2.2.2 endpoints keyed by court AND instance (#436, #457, ADR 0079).
//!
//! Every entry below was audited against public `.jus.br` documentation on 2026-12-22 without
//! sending any request to any court service. Entries whose URL or private-lawyer access could not
//! be verified from official court documentation — or that have not completed per-court
//! homologation (`docs/domain/pje-mni-homologation.md`) — stay disabled (`verified = false`,
//! `homologated = false`).
//!
//! Each entry carries its explicit `CourtInstance` (`First`, `Second`, `Superior`). A case on
//! appeal or with an unknown/unmatched instance goes to assisted filing until a dedicated,
//! verified, homologated entry exists for that `(court_code, instance)`.
//!
//! TJSP (`8.26`) is intentionally excluded: TJSP does not use PJe (it uses e-SAJ and is migrating
//! to eproc under Res. TJSP 963/2025).

use crate::services::court_filing::CourtFilerError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourtInstance {
    First,
    Second,
    Superior,
}

impl CourtInstance {
    pub fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim) {
            Some("first") => Some(Self::First),
            Some("second") => Some(Self::Second),
            Some("superior") => Some(Self::Superior),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
            Self::Superior => "superior",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MniEndpointEntry {
    pub court_code: &'static str,
    pub court_name: &'static str,
    pub instance: CourtInstance,
    pub url: &'static str,
    pub verified: bool,
    pub homologated: bool,
}

impl MniEndpointEntry {
    pub const fn is_enabled(&self) -> bool {
        self.verified && self.homologated
    }
}

/// Static allowlist of CNJ PJe `(court_code, instance)` pairs to explicit HTTPS MNI endpoints.
/// Never interpolates user or DB input into hostnames or URLs.
///
/// Audit date: 2026-12-22.
pub const PJE_MNI_ENDPOINTS: &[MniEndpointEntry] = &[
    // 4.01 TRF1 (1º grau) — Referenced in PGE-PR PJe integration docs (`https://pje1g.trf1.jus.br/pje/intercomunicacao?wsdl`),
    // checked 2026-12-22. No official TRF1 public page confirming open private-lawyer MNI 2.2.2 filing without
    // institutional accreditation. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.01",
        court_name: "TRF1",
        instance: CourtInstance::First,
        url: "https://pje1g.trf1.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 4.03 TRF3 (1º grau) — Public docs conflict between `pje1g.trf3.jus.br` and `pje1gr.trf3.jus.br`, and SETIC requires
    // prior system/IP accreditation, checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.03",
        court_name: "TRF3",
        instance: CourtInstance::First,
        url: "https://pje1g.trf3.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 4.05 TRF5 (2º grau) — `pje.trf5.jus.br` is TRF5 2º grau (1º grau uses per-Seção Judiciária hosts),
    // checked 2026-12-22. No official TRF5 public page confirming private-lawyer MNI 2.2.2 filing URL/auth.
    // Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.05",
        court_name: "TRF5",
        instance: CourtInstance::Second,
        url: "https://pje.trf5.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.00 TST (tribunal superior) — No official TST public documentation confirming a private-lawyer MNI 2.2.2
    // filing URL, checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "5.00",
        court_name: "TST",
        instance: CourtInstance::Superior,
        url: "https://pje.tst.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.01 TRT1 (1º grau) — No official TRT1 public documentation confirming open private-lawyer MNI 2.2.2 filing;
    // Labor Justice (CSJT/TRTs) restricts MNI to institutional agreements (convênios), checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.01",
        court_name: "TRT1",
        instance: CourtInstance::First,
        url: "https://pje.trt1.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.02 TRT2 (1º grau) — No official TRT2 public documentation confirming open private-lawyer MNI 2.2.2 filing;
    // Labor Justice restricts MNI to institutional agreements, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.02",
        court_name: "TRT2",
        instance: CourtInstance::First,
        url: "https://pje.trt2.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.03 TRT3 (1º grau) — Official TRT3 portal (`trt3.jus.br`) confirms MNI web services require a formal institutional
    // cooperation agreement (convênio) and are not open to private lawyers, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.03",
        court_name: "TRT3",
        instance: CourtInstance::First,
        url: "https://pje.trt3.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.04 TRT4 (1º grau) — No official TRT4 public documentation confirming open private-lawyer MNI 2.2.2 filing,
    // checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "5.04",
        court_name: "TRT4",
        instance: CourtInstance::First,
        url: "https://pje.trt4.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.15 TRT15 (1º grau) — Official TRT15 docs (`trt15.jus.br`) point to MNI 3.0 (`/pje-integracao-api/mni300/intercomunicacao`),
    // not MNI 2.2.2 `/primeirograu/intercomunicacao`, and require institutional accreditation, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.15",
        court_name: "TRT15",
        instance: CourtInstance::First,
        url: "https://pje.trt15.jus.br/pje-integracao-api/mni300/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.07 TJDFT (1º grau) — Official TJDFT pages (`tjdft.jus.br`) document MNI integration with PCDF/PMDF/MPDFT,
    // not an open private-lawyer MNI 2.2.2 filing URL (2º grau is `pje2i.tjdft.jus.br`), checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.07",
        court_name: "TJDFT",
        instance: CourtInstance::First,
        url: "https://pje.tjdft.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.13 TJMG (1º grau) — Official TJMG docs (`tjmg.jus.br`) confirm MNI access requires a formal request to the
    // Presidency for institutional integration (and TJMG is migrating workflows to eproc), checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.13",
        court_name: "TJMG",
        instance: CourtInstance::First,
        url: "https://pje.tjmg.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.19 TJRJ (1º grau) — Official TJRJ portal (`tjrj.jus.br`, "Acesso Automatizado por Sistemas Externos") documents
    // `https://www12.tjrj.jus.br/mni/Servico.svc` and requires formal DGTEC registration for partner agencies,
    // checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.19",
        court_name: "TJRJ",
        instance: CourtInstance::First,
        url: "https://www12.tjrj.jus.br/mni/Servico.svc",
        verified: false,
        homologated: false,
    },
];

pub fn all_mni_endpoints() -> &'static [MniEndpointEntry] {
    PJE_MNI_ENDPOINTS
}

pub fn mni_endpoint_entry(court_code: &str) -> Option<&'static MniEndpointEntry> {
    let trimmed = court_code.trim();
    PJE_MNI_ENDPOINTS.iter().find(|entry| entry.court_code == trimmed)
}

pub fn mni_endpoint_entry_for_instance(court_code: &str, instance: CourtInstance) -> Option<&'static MniEndpointEntry> {
    let trimmed = court_code.trim();
    PJE_MNI_ENDPOINTS
        .iter()
        .find(|entry| entry.court_code == trimmed && entry.instance == instance)
}

/// Returns the HTTPS MNI URL ONLY if the `(court_code, instance)` entry is verified and homologated.
pub fn verified_mni_endpoint_for_court_instance(court_code: &str, instance: CourtInstance) -> Option<&'static str> {
    mni_endpoint_entry_for_instance(court_code, instance)
        .filter(|entry| entry.is_enabled() && entry.url.starts_with("https://"))
        .map(|entry| entry.url)
}

/// Returns the HTTPS MNI URL ONLY if any entry for `court_code` is verified and homologated.
pub fn verified_mni_endpoint_for_court(court_code: &str) -> Option<&'static str> {
    let trimmed = court_code.trim();
    PJE_MNI_ENDPOINTS
        .iter()
        .find(|entry| entry.court_code == trimmed && entry.is_enabled() && entry.url.starts_with("https://"))
        .map(|entry| entry.url)
}

/// Production endpoint lookup for `PjeMniCourtFiler` requiring both court code and matching instance.
pub fn mni_endpoint_for_court_instance(
    court_code: &str,
    instance: Option<CourtInstance>,
) -> Result<&'static str, CourtFilerError> {
    let Some(inst) = instance else {
        return Err(CourtFilerError::validation("instance_unknown"));
    };
    let Some(entry) = mni_endpoint_entry_for_instance(court_code, inst) else {
        return Err(CourtFilerError::validation("instance_unsupported"));
    };
    if entry.is_enabled() && entry.url.starts_with("https://") {
        return Ok(entry.url);
    }
    Err(CourtFilerError::failure("unsupported_court_endpoint", false))
}

/// Production endpoint lookup for `PjeMniCourtFiler`: refuses unverified, unhomologated, or unknown courts.
/// Never hands off ("confira no tribunal") because no request has left the server.
pub fn mni_endpoint_for_court(court_code: &str) -> Result<&'static str, CourtFilerError> {
    verified_mni_endpoint_for_court(court_code)
        .ok_or_else(|| CourtFilerError::failure("unsupported_court_endpoint", false))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MniEnvironment {
    Production,
    Homologation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MniHomologationEndpointEntry {
    pub court_code: &'static str,
    pub court_name: &'static str,
    pub instance: CourtInstance,
    pub url: &'static str,
    pub verified: bool,
}

impl MniHomologationEndpointEntry {
    pub const fn is_enabled(&self) -> bool {
        self.verified && !self.url.is_empty()
    }
}

/// Separate environment switch for court homologation/training endpoints (#457).
/// Completely independent of `PJE_MNI_ENABLED` and off by default.
pub fn pje_mni_homologation_enabled() -> bool {
    matches!(
        std::env::var("PJE_MNI_HOMOLOGATION_ENABLED").as_deref(),
        Ok("true" | "1" | "TRUE")
    )
}

/// Separate allowlist of PJe MNI 2.2.2 **homologation / training** endpoints (#457).
/// Never shared with `PJE_MNI_ENDPOINTS` (production). TJSP stays excluded.
///
/// Empty on purpose: no court publishes an address we could confirm. A probe presents a real lawyer's
/// certificate, so an entry is added only with the court's official address, its source and the date it
/// was checked, never with a guessed host name.
pub const PJE_MNI_HOMOLOGATION_ENDPOINTS: &[MniHomologationEndpointEntry] = &[];

pub fn all_homologation_endpoints() -> &'static [MniHomologationEndpointEntry] {
    PJE_MNI_HOMOLOGATION_ENDPOINTS
}

pub fn verified_homologation_endpoint_for_court_instance(
    court_code: &str,
    instance: CourtInstance,
) -> Option<&'static str> {
    let trimmed = court_code.trim();
    PJE_MNI_HOMOLOGATION_ENDPOINTS
        .iter()
        .find(|e| e.court_code == trimmed && e.instance == instance && e.is_enabled() && e.url.starts_with("https://"))
        .map(|e| e.url)
}

/// True only when `url` exactly matches a verified HTTPS entry in `PJE_MNI_HOMOLOGATION_ENDPOINTS`
/// and NEVER matches any production endpoint URL.
pub fn is_allowlisted_homologation_endpoint(url: &str) -> bool {
    homologation_allows(url, PJE_MNI_ENDPOINTS, PJE_MNI_HOMOLOGATION_ENDPOINTS)
}

/// True only when `url` exactly matches an enabled HTTPS entry in `PJE_MNI_ENDPOINTS`
/// and NEVER matches any homologation endpoint URL.
pub fn is_allowlisted_endpoint(url: &str) -> bool {
    production_allows(url, PJE_MNI_ENDPOINTS, PJE_MNI_HOMOLOGATION_ENDPOINTS)
}

fn homologation_allows(
    url: &str,
    production: &[MniEndpointEntry],
    homologation: &[MniHomologationEndpointEntry],
) -> bool {
    url.starts_with("https://")
        && !production.iter().any(|p| p.url == url)
        && homologation.iter().any(|h| h.is_enabled() && h.url == url)
}

fn production_allows(
    url: &str,
    production: &[MniEndpointEntry],
    homologation: &[MniHomologationEndpointEntry],
) -> bool {
    url.starts_with("https://")
        && !homologation.iter().any(|h| h.url == url)
        && production.iter().any(|p| p.is_enabled() && p.url == url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tjsp_is_excluded_and_all_unverified_entries_are_disabled_by_default() {
        assert!(mni_endpoint_entry("8.26").is_none());
        assert!(verified_mni_endpoint_for_court("8.26").is_none());
        assert!(mni_endpoint_entry_for_instance("5.02", CourtInstance::First).is_some());
        assert!(mni_endpoint_entry_for_instance("5.02", CourtInstance::Second).is_none());
        assert_eq!(
            mni_endpoint_for_court_instance("5.02", None),
            Err(CourtFilerError::validation("instance_unknown"))
        );
        assert_eq!(
            mni_endpoint_for_court_instance("5.02", Some(CourtInstance::Second)),
            Err(CourtFilerError::validation("instance_unsupported"))
        );

        for entry in all_mni_endpoints() {
            assert!(entry.url.starts_with("https://"), "{} must be https", entry.court_code);
            assert!(
                !entry.is_enabled(),
                "{} must stay off until verified and homologated",
                entry.court_code
            );
            assert!(verified_mni_endpoint_for_court_instance(entry.court_code, entry.instance).is_none());
            assert!(!is_allowlisted_endpoint(entry.url));
            assert!(!is_allowlisted_homologation_endpoint(entry.url));
        }
    }

    #[test]
    fn homologation_entries_are_separate_from_production_and_disabled_by_default() {
        for h in all_homologation_endpoints() {
            assert_ne!(h.court_code, "8.26", "TJSP must stay excluded from homologation");
            assert!(
                h.url.starts_with("https://"),
                "{} homologation must be https",
                h.court_code
            );
            assert!(
                !h.is_enabled(),
                "{} homologation must stay off by default",
                h.court_code
            );
            assert!(
                !all_mni_endpoints().iter().any(|p| p.url == h.url),
                "homologation URL {} must never equal a production URL",
                h.url
            );
            assert!(!is_allowlisted_endpoint(h.url));
            assert!(!is_allowlisted_homologation_endpoint(h.url));
        }
    }

    const LIVE: &str = "https://court.example.test/live";
    const TRAINING: &str = "https://court.example.test/training";

    fn production_entry(url: &'static str) -> MniEndpointEntry {
        MniEndpointEntry {
            court_code: "5.02",
            court_name: "Invented court",
            instance: CourtInstance::First,
            url,
            verified: true,
            homologated: true,
        }
    }

    fn homologation_entry(url: &'static str) -> MniHomologationEndpointEntry {
        MniHomologationEndpointEntry {
            court_code: "5.02",
            court_name: "Invented court (training)",
            instance: CourtInstance::First,
            url,
            verified: true,
        }
    }

    #[test]
    fn switched_on_lists_never_accept_each_others_address() {
        let (production, homologation) = ([production_entry(LIVE)], [homologation_entry(TRAINING)]);
        assert!(production_allows(LIVE, &production, &homologation));
        assert!(!production_allows(TRAINING, &production, &homologation));
        assert!(homologation_allows(TRAINING, &production, &homologation));
        assert!(!homologation_allows(LIVE, &production, &homologation));
    }

    #[test]
    fn an_address_present_in_both_lists_is_refused_by_both() {
        let (production, homologation) = ([production_entry(LIVE)], [homologation_entry(LIVE)]);
        assert!(!production_allows(LIVE, &production, &homologation));
        assert!(!homologation_allows(LIVE, &production, &homologation));
    }
}
