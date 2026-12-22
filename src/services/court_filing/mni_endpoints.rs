//! Audited static allowlist of PJe MNI 2.2.2 endpoints (#436, ADR 0079).
//!
//! Every entry below was audited against public `.jus.br` documentation on 2026-12-22 without
//! sending any request to any court service. Entries whose URL or private-lawyer access could not
//! be verified from official court documentation — or that have not completed per-court
//! homologation (`docs/domain/pje-mni-homologation.md`) — stay disabled (`verified = false`,
//! `homologated = false`).
//!
//! TJSP (`8.26`) is intentionally excluded: TJSP does not use PJe (it uses e-SAJ and is migrating
//! to eproc under Res. TJSP 963/2025).

use crate::services::court_filing::CourtFilerError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MniEndpointEntry {
    pub court_code: &'static str,
    pub court_name: &'static str,
    pub url: &'static str,
    pub verified: bool,
    pub homologated: bool,
}

impl MniEndpointEntry {
    pub const fn is_enabled(&self) -> bool {
        self.verified && self.homologated
    }
}

/// Static allowlist of CNJ PJe court codes (`J.TR`) to explicit HTTPS MNI endpoints.
/// Never interpolates user or DB input into hostnames or URLs.
///
/// Audit date: 2026-12-22.
pub const PJE_MNI_ENDPOINTS: &[MniEndpointEntry] = &[
    // 4.01 TRF1 — Referenced in PGE-PR PJe integration docs (`https://pje1g.trf1.jus.br/pje/intercomunicacao?wsdl`),
    // checked 2026-12-22. No official TRF1 public page confirming open private-lawyer MNI 2.2.2 filing without
    // institutional accreditation. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.01",
        court_name: "TRF1",
        url: "https://pje1g.trf1.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 4.03 TRF3 — Public docs conflict between `pje1g.trf3.jus.br` and `pje1gr.trf3.jus.br`, and SETIC requires
    // prior system/IP accreditation, checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.03",
        court_name: "TRF3",
        url: "https://pje1g.trf3.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 4.05 TRF5 — Cited in secondary PJe manuals (`https://pje.trf5.jus.br/pje/intercomunicacao?wsdl`),
    // checked 2026-12-22. No official TRF5 public page confirming private-lawyer MNI 2.2.2 filing URL/auth.
    // Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "4.05",
        court_name: "TRF5",
        url: "https://pje.trf5.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.00 TST — No official TST public documentation confirming a private-lawyer MNI 2.2.2 filing URL,
    // checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "5.00",
        court_name: "TST",
        url: "https://pje.tst.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.01 TRT1 — No official TRT1 public documentation confirming open private-lawyer MNI 2.2.2 filing;
    // Labor Justice (CSJT/TRTs) restricts MNI to institutional agreements (convênios), checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.01",
        court_name: "TRT1",
        url: "https://pje.trt1.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.02 TRT2 — No official TRT2 public documentation confirming open private-lawyer MNI 2.2.2 filing;
    // Labor Justice restricts MNI to institutional agreements, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.02",
        court_name: "TRT2",
        url: "https://pje.trt2.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.03 TRT3 — Official TRT3 portal (`trt3.jus.br`) confirms MNI web services require a formal institutional
    // cooperation agreement (convênio) and are not open to private lawyers, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.03",
        court_name: "TRT3",
        url: "https://pje.trt3.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.04 TRT4 — No official TRT4 public documentation confirming open private-lawyer MNI 2.2.2 filing,
    // checked 2026-12-22. Disabled until verified & homologated.
    MniEndpointEntry {
        court_code: "5.04",
        court_name: "TRT4",
        url: "https://pje.trt4.jus.br/primeirograu/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 5.15 TRT15 — Official TRT15 docs (`trt15.jus.br`) point to MNI 3.0 (`/pje-integracao-api/mni300/intercomunicacao`),
    // not MNI 2.2.2 `/primeirograu/intercomunicacao`, and require institutional accreditation, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "5.15",
        court_name: "TRT15",
        url: "https://pje.trt15.jus.br/pje-integracao-api/mni300/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.07 TJDFT — Official TJDFT pages (`tjdft.jus.br`) document MNI integration with PCDF/PMDF/MPDFT,
    // not an open private-lawyer MNI 2.2.2 filing URL, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.07",
        court_name: "TJDFT",
        url: "https://pje.tjdft.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.13 TJMG — Official TJMG docs (`tjmg.jus.br`) confirm MNI access requires a formal request to the
    // Presidency for institutional integration (and TJMG is migrating workflows to eproc), checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.13",
        court_name: "TJMG",
        url: "https://pje.tjmg.jus.br/pje/intercomunicacao",
        verified: false,
        homologated: false,
    },
    // 8.19 TJRJ — Official TJRJ portal (`tjrj.jus.br`, "Acesso Automatizado por Sistemas Externos") documents
    // `https://www12.tjrj.jus.br/mni/Servico.svc` (replacing the previously guessed `tjrj.pje.jus.br/1g/intercomunicacao`)
    // and requires formal DGTEC registration (`mni@tjrj.jus.br`) for partner agencies, checked 2026-12-22.
    MniEndpointEntry {
        court_code: "8.19",
        court_name: "TJRJ",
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

/// Returns the HTTPS MNI URL ONLY if the court entry is both publicly verified and homologated.
pub fn verified_mni_endpoint_for_court(court_code: &str) -> Option<&'static str> {
    mni_endpoint_entry(court_code)
        .filter(|entry| entry.is_enabled() && entry.url.starts_with("https://"))
        .map(|entry| entry.url)
}

/// Production endpoint lookup for `PjeMniCourtFiler`: refuses unverified, unhomologated, or unknown courts.
/// Never hands off ("confira no tribunal") because no request has left the server.
pub fn mni_endpoint_for_court(court_code: &str) -> Result<&'static str, CourtFilerError> {
    verified_mni_endpoint_for_court(court_code)
        .ok_or_else(|| CourtFilerError::failure("unsupported_court_endpoint", false))
}

/// True only when `url` exactly matches an enabled HTTPS entry in `PJE_MNI_ENDPOINTS`.
pub fn is_allowlisted_endpoint(url: &str) -> bool {
    url.starts_with("https://")
        && PJE_MNI_ENDPOINTS
            .iter()
            .any(|entry| entry.is_enabled() && entry.url == url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tjsp_is_excluded_and_all_unverified_entries_are_disabled_by_default() {
        assert!(mni_endpoint_entry("8.26").is_none());
        assert!(verified_mni_endpoint_for_court("8.26").is_none());

        for entry in all_mni_endpoints() {
            assert!(entry.url.starts_with("https://"), "{} must be https", entry.court_code);
            assert!(
                !entry.is_enabled(),
                "{} must stay off until verified and homologated",
                entry.court_code
            );
            assert!(verified_mni_endpoint_for_court(entry.court_code).is_none());
            assert!(!is_allowlisted_endpoint(entry.url));
        }
    }
}
