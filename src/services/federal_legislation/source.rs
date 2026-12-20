//! Official federal legislation HTTP source (#216, ADR 0081).
//!
//! Strictly gated behind `FEDERAL_LEGISLATION_SYNC_ENABLED=true`, refuses to run in the
//! `testing` environment, disables HTTP redirects (`Policy::none()`), caps responses at 5 MiB,
//! and validates every endpoint against [`super::OFFICIAL_LEGISLATION_HOSTS`].

use std::time::Duration;

use laravel::config::app::Environment;
use laravel::http::client::reqwest::{self, redirect::Policy};

use crate::config::services::FederalLegislation;

use super::provenance::validate_official_legislation_url;
use super::{FederalLegislationSource, LegislationError, NormImportRecord, SourceFuture};

/// Maximum JSON payload accepted from an official legislation endpoint (5 MiB).
pub const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct OfficialHttpLegislationSource {
    enabled: bool,
    endpoints: Vec<String>,
}

impl OfficialHttpLegislationSource {
    pub fn from_config(config: &FederalLegislation, endpoints: Vec<String>) -> Self {
        Self {
            enabled: config.sync_enabled,
            endpoints,
        }
    }

    async fn fetch_inner(&self) -> Result<Vec<NormImportRecord>, LegislationError> {
        if !self.enabled || laravel::config().app.env == Environment::Testing {
            return Err(LegislationError::SyncDisabled);
        }
        let mut records = Vec::new();
        for endpoint in &self.endpoints {
            let safe_url = validate_official_legislation_url(endpoint)?;
            let batch = fetch_norms_from_url(&safe_url).await?;
            records.extend(batch);
        }
        Ok(records)
    }
}

fn build_http_client() -> Result<reqwest::Client, LegislationError> {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|err| LegislationError::Network(err.to_string()))
}

/// Fetches and parses a JSON legislation feed from an official federal HTTPS `url` without
/// following redirects and with a hard response body limit of [`MAX_RESPONSE_BYTES`].
/// Always refuses to run in `Environment::Testing` and validates `url` against official hosts.
pub async fn fetch_norms_from_url(url: &str) -> Result<Vec<NormImportRecord>, LegislationError> {
    if laravel::config().app.env == Environment::Testing {
        return Err(LegislationError::SyncDisabled);
    }
    let safe_url = validate_official_legislation_url(url)?;
    fetch_norms_raw(&safe_url).await
}

/// Internal loopback-only helper for offline redirect/body-limit tests (never reaches the network).
#[doc(hidden)]
pub async fn fetch_norms_from_loopback_for_test(url: &str) -> Result<Vec<NormImportRecord>, LegislationError> {
    if !url.starts_with("http://127.0.0.1:") {
        return Err(LegislationError::UntrustedSourceUrl(url.to_string()));
    }
    fetch_norms_raw(url).await
}

async fn fetch_norms_raw(url: &str) -> Result<Vec<NormImportRecord>, LegislationError> {
    let client = build_http_client()?;
    let response = client
        .get(url)
        .header("accept", "application/json")
        .header("user-agent", "ActaZ-FederalLegislationSync/1.0")
        .send()
        .await
        .map_err(|err| LegislationError::Network(err.to_string()))?;

    let status = response.status();
    if status.is_redirection() {
        return Err(LegislationError::RedirectBlocked(url.to_string()));
    }
    if !status.is_success() {
        return Err(LegislationError::Network(format!("HTTP {status}")));
    }

    let bytes = read_bounded_body(response, MAX_RESPONSE_BYTES).await?;
    serde_json::from_slice(&bytes).map_err(|err| LegislationError::Network(err.to_string()))
}

async fn read_bounded_body(mut response: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>, LegislationError> {
    if let Some(len) = response.content_length()
        && len > max_bytes as u64
    {
        return Err(LegislationError::Network(format!(
            "resposta excede o limite de {max_bytes} bytes"
        )));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| LegislationError::Network(err.to_string()))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(LegislationError::Network(format!(
                "resposta excede o limite de {max_bytes} bytes"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

impl FederalLegislationSource for OfficialHttpLegislationSource {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<NormImportRecord>, LegislationError>> {
        Box::pin(self.fetch_inner())
    }
}
