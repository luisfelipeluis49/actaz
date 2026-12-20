//! Official STF/STJ HTTP authority source (#215, ADR 0080).
//!
//! Strictly gated behind `LEGAL_AUTHORITIES_SYNC_ENABLED=true`, refuses to run in the
//! `testing` environment, and validates every endpoint against [`super::OFFICIAL_HOSTS`].

use laravel::config::app::Environment;
use laravel::http::client;

use crate::config::services::LegalAuthorities;

use super::provenance::validate_official_source_url;
use super::{AuthorityError, AuthorityImportRecord, LegalAuthoritySource, SourceFuture};

/// HTTP source that fetches structured authority feeds exclusively from official STF/STJ HTTPS hosts.
#[derive(Clone, Debug)]
pub struct OfficialHttpAuthoritySource {
    enabled: bool,
    endpoints: Vec<String>,
}

impl OfficialHttpAuthoritySource {
    pub fn from_config(config: &LegalAuthorities, endpoints: Vec<String>) -> Self {
        Self {
            enabled: config.sync_enabled,
            endpoints,
        }
    }

    async fn fetch_inner(&self) -> Result<Vec<AuthorityImportRecord>, AuthorityError> {
        if !self.enabled || laravel::config().app.env == Environment::Testing {
            return Err(AuthorityError::SyncDisabled);
        }
        let mut records = Vec::new();
        for endpoint in &self.endpoints {
            let safe_url = validate_official_source_url(endpoint)?;
            let batch = fetch_official_endpoint(&safe_url).await?;
            records.extend(batch);
        }
        Ok(records)
    }
}

async fn fetch_official_endpoint(url: &str) -> Result<Vec<AuthorityImportRecord>, AuthorityError> {
    let records: Vec<AuthorityImportRecord> = client::get(url)
        .header("accept", "application/json")
        .header("user-agent", "ActaZ-LegalAuthoritySync/1.0")
        .ensure_successful()
        .await
        .map_err(|err| AuthorityError::Network(err.to_string()))?
        .json()
        .map_err(|err| AuthorityError::Network(err.to_string()))?;
    Ok(records)
}

impl LegalAuthoritySource for OfficialHttpAuthoritySource {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<AuthorityImportRecord>, AuthorityError>> {
        Box::pin(self.fetch_inner())
    }
}
