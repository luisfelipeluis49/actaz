//! The production and the test address list side by side, with their switches (#457, ADR 0079).
//!
//! Everything that picks or checks an address asks one book, so a test can run the product's own filer,
//! probe and transport against two local servers with both lists switched on.

use crate::services::court_filing::CourtFilerError;
use crate::services::court_filing::mni_endpoints::{
    CourtInstance, MniEndpointEntry, MniEnvironment, MniHomologationEndpointEntry, PJE_MNI_ENDPOINTS,
    PJE_MNI_HOMOLOGATION_ENDPOINTS, homologation_allows, pje_mni_homologation_enabled, production_allows,
};
use crate::services::court_filing::mni_send::MniTransportError;
use crate::services::court_filing::pje_mni::pje_mni_enabled;

const LOOPBACK_HTTPS: &str = "https://127.0.0.1:";

#[derive(Clone, Copy)]
pub struct MniAddressBook {
    production: &'static [MniEndpointEntry],
    homologation: &'static [MniHomologationEndpointEntry],
    /// Both switches on without the environment. Only a book of loopback addresses can have this.
    loopback_test: bool,
}

impl MniAddressBook {
    /// The lists that ship with the product, behind `PJE_MNI_ENABLED` and `PJE_MNI_HOMOLOGATION_ENABLED`.
    pub const LIVE: Self = Self {
        production: PJE_MNI_ENDPOINTS,
        homologation: PJE_MNI_HOMOLOGATION_ENDPOINTS,
        loopback_test: false,
    };

    /// Two switched-on lists for a test. Panics on an address outside this computer.
    pub fn for_loopback_test(
        production: &'static [MniEndpointEntry],
        homologation: &'static [MniHomologationEndpointEntry],
    ) -> Self {
        let urls = production
            .iter()
            .map(|e| e.url)
            .chain(homologation.iter().map(|e| e.url));
        for url in urls {
            assert!(url.starts_with(LOOPBACK_HTTPS), "loopback HTTPS addresses only");
        }
        Self {
            production,
            homologation,
            loopback_test: true,
        }
    }

    pub(super) const fn is_loopback_test(&self) -> bool {
        self.loopback_test
    }

    pub fn homologation_enabled(&self) -> bool {
        self.loopback_test || pje_mni_homologation_enabled()
    }

    fn production_enabled(&self) -> bool {
        self.loopback_test || pje_mni_enabled()
    }

    pub fn has_production_entry(&self, court_code: &str, instance: CourtInstance) -> bool {
        self.production_entry(court_code, instance).is_some()
    }

    fn production_entry(&self, court_code: &str, instance: CourtInstance) -> Option<&'static MniEndpointEntry> {
        let code = court_code.trim();
        self.production
            .iter()
            .find(|e| e.court_code == code && e.instance == instance)
    }

    /// The address of a verified and homologated court. Nothing has left the server when it refuses.
    pub fn production_url(&self, court_code: &str, instance: CourtInstance) -> Result<&'static str, CourtFilerError> {
        let Some(entry) = self.production_entry(court_code, instance) else {
            return Err(CourtFilerError::validation("instance_unsupported"));
        };
        if entry.is_enabled() && entry.url.starts_with("https://") {
            return Ok(entry.url);
        }
        Err(CourtFilerError::failure("unsupported_court_endpoint", false))
    }

    pub fn homologation_url(&self, court_code: &str, instance: CourtInstance) -> Option<&'static str> {
        let code = court_code.trim();
        self.homologation
            .iter()
            .find(|e| e.court_code == code && e.instance == instance && e.is_enabled() && e.url.starts_with("https://"))
            .map(|e| e.url)
    }

    /// Asked by the transport right before it opens the certificate, whatever chose the address.
    pub(super) fn check(&self, environment: MniEnvironment, url: &str) -> Result<(), MniTransportError> {
        let (enabled, allowed, code) = match environment {
            MniEnvironment::Production => (
                self.production_enabled(),
                production_allows(url, self.production, self.homologation),
                "unverified_court_endpoint",
            ),
            MniEnvironment::Homologation => (
                self.homologation_enabled(),
                homologation_allows(url, self.production, self.homologation),
                "unverified_homologation_endpoint",
            ),
        };
        if !enabled {
            return Err(MniTransportError::Disabled);
        }
        if !allowed {
            return Err(MniTransportError::PreSend { code, retryable: false });
        }
        Ok(())
    }
}
