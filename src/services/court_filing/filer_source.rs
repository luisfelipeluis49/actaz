//! Injectable source of the filer behind the automated send, so HTTP tests can play the court (#457).

use std::sync::Arc;

use crate::services::court_filing::{
    CourtFiler, DisabledCloudA3Signer, LiveMniTransport, PjeMniCourtFiler, shared_rate_limiter,
};

pub trait AutomatedFilerSource: Send + Sync {
    fn pje_mni(&self, actor_id: i64, credential_id: i64) -> Arc<dyn CourtFiler>;
}

/// The product's filer, which reaches only the courts switched on in `mni_endpoints.rs`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveFilerSource;

impl AutomatedFilerSource for LiveFilerSource {
    fn pje_mni(&self, actor_id: i64, credential_id: i64) -> Arc<dyn CourtFiler> {
        Arc::new(PjeMniCourtFiler::new(
            actor_id,
            Some(credential_id),
            Arc::new(LiveMniTransport::default()),
            Arc::new(DisabledCloudA3Signer),
            shared_rate_limiter(),
        ))
    }
}
