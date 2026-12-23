use laravel::queue::{Queueable, job};

use crate::config::services::FederalLegislation;
use crate::services::federal_legislation::{
    FederalLegislationSource, LegislationError, OfficialHttpLegislationSource, SyncReport, sync_from_source,
};

/// Scheduled refresh of the global Brazilian federal legislation corpus (#216, ADR 0081).
/// Off by default (`FEDERAL_LEGISLATION_SYNC_ENABLED=false`) and never makes network calls in tests.
#[derive(Default, Queueable)]
pub struct RefreshFederalLegislation;

impl RefreshFederalLegislation {
    /// Executes a refresh against any [`FederalLegislationSource`] (used by tests with fixtures).
    pub async fn run_with_source(source: &dyn FederalLegislationSource) -> Result<SyncReport, LegislationError> {
        sync_from_source(source).await
    }
}

#[job(name = "app::jobs::refresh_federal_legislation::RefreshFederalLegislation")]
impl RefreshFederalLegislation {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = laravel::config().section::<FederalLegislation>().clone();
        if !config.sync_enabled {
            return Ok(());
        }
        let source = OfficialHttpLegislationSource::from_config(&config, Vec::new());
        let report = match Self::run_with_source(&source).await {
            Ok(report) => report,
            Err(LegislationError::SyncDisabled) => return Ok(()),
            Err(err) => return Err(laravel::Error::msg(err.to_string())),
        };
        tracing::info!(
            norms_inserted = report.norms_inserted,
            norms_updated = report.norms_updated,
            articles_added = report.articles_added,
            articles_amended = report.articles_amended,
            articles_revoked = report.articles_revoked,
            rejected_quality = report.rejected_quality,
            rejected_provenance = report.rejected_provenance,
            "federal legislation corpus refresh finished"
        );
        Ok(())
    }
}
