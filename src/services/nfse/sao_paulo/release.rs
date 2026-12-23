//! Last barrier before a real note (issue #459).

use crate::services::nfse::NFSE_PRODUCTION_RELEASED;
use crate::services::nfse::provider::NfseTransportError;

/// Proof that real notes may be created or cancelled. The operations that do so ask for it, so they
/// cannot be called without passing the barrier.
pub(super) struct ReleasePermit(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReleaseGate {
    /// Follows `NFSE_PRODUCTION_RELEASED`.
    Product,
    /// Tests against a server on this same machine.
    Loopback,
}

impl ReleaseGate {
    pub(super) fn permit(self) -> Result<ReleasePermit, NfseTransportError> {
        if self == Self::Loopback || NFSE_PRODUCTION_RELEASED {
            return Ok(ReleasePermit(()));
        }
        Err(NfseTransportError::Config(
            "production issuing is not released".to_owned(),
        ))
    }
}
