use laravel::queue::{Queueable, job};

use crate::config::services::LegalAuthorities;
use crate::services::legal_authorities::{
    AuthorityError, LegalAuthoritySource, OfficialHttpAuthoritySource, SyncReport, sync_from_source,
};

/// Scheduled refresh of the global STF/STJ legal-authority corpus (#215, ADR 0080).
/// Off by default (`LEGAL_AUTHORITIES_SYNC_ENABLED=false`) and never makes network calls in tests.
#[derive(Default, Queueable)]
pub struct RefreshLegalAuthorities;

impl RefreshLegalAuthorities {
    /// Executes a refresh against any [`LegalAuthoritySource`] (used by tests with fixtures).
    pub async fn run_with_source(source: &dyn LegalAuthoritySource) -> Result<SyncReport, AuthorityError> {
        sync_from_source(source).await
    }
}

#[job(name = "app::jobs::refresh_legal_authorities::RefreshLegalAuthorities")]
impl RefreshLegalAuthorities {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = laravel::config().section::<LegalAuthorities>().clone();
        if !config.sync_enabled {
            return Ok(());
        }
        let source = OfficialHttpAuthoritySource::from_config(&config, Vec::new());
        let report = match Self::run_with_source(&source).await {
            Ok(report) => report,
            Err(AuthorityError::SyncDisabled) => return Ok(()),
            Err(err) => return Err(laravel::Error::msg(err.to_string())),
        };
        tracing::info!(
            inserted = report.inserted,
            text_updated = report.text_updated,
            status_updated = report.status_updated,
            both_updated = report.both_updated,
            unchanged = report.unchanged,
            rejected = report.rejected,
            "legal-authority corpus refresh finished"
        );
        Ok(())
    }
}
