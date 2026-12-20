//! Official STF/STJ HTTP authority source (#215, ADR 0080).
//!
//! Strictly gated behind `LEGAL_AUTHORITIES_SYNC_ENABLED=true`, refuses to run in the
//! `testing` environment, and validates every endpoint against [`super::OFFICIAL_HOSTS`].

use std::time::Duration;

use laravel::config::app::Environment;
use laravel::http::client::reqwest::{self, redirect::Policy};

use crate::config::services::LegalAuthorities;

use super::provenance::validate_official_source_url;
use super::{AuthorityError, AuthorityImportRecord, LegalAuthoritySource, SourceFuture};

/// Maximum JSON payload accepted from an official authority endpoint (5 MiB).
pub const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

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
            let batch = fetch_records_from_url(&safe_url).await?;
            records.extend(batch);
        }
        Ok(records)
    }
}

fn build_http_client() -> Result<reqwest::Client, AuthorityError> {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|err| AuthorityError::Network(err.to_string()))
}

/// Fetches and parses a JSON authority feed from `url` without following HTTP redirects
/// and with a hard response body limit of [`MAX_RESPONSE_BYTES`].
pub async fn fetch_records_from_url(url: &str) -> Result<Vec<AuthorityImportRecord>, AuthorityError> {
    let client = build_http_client()?;
    let response = client
        .get(url)
        .header("accept", "application/json")
        .header("user-agent", "ActaZ-LegalAuthoritySync/1.0")
        .send()
        .await
        .map_err(|err| AuthorityError::Network(err.to_string()))?;

    let status = response.status();
    if status.is_redirection() {
        return Err(AuthorityError::RedirectBlocked(url.to_string()));
    }
    if !status.is_success() {
        return Err(AuthorityError::Network(format!("HTTP {status}")));
    }

    let bytes = read_bounded_body(response, MAX_RESPONSE_BYTES).await?;
    serde_json::from_slice(&bytes).map_err(|err| AuthorityError::Network(err.to_string()))
}

async fn read_bounded_body(mut response: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>, AuthorityError> {
    if let Some(len) = response.content_length()
        && len > max_bytes as u64
    {
        return Err(AuthorityError::Network(format!(
            "resposta excede o limite de {max_bytes} bytes"
        )));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| AuthorityError::Network(err.to_string()))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(AuthorityError::Network(format!(
                "resposta excede o limite de {max_bytes} bytes"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

impl LegalAuthoritySource for OfficialHttpAuthoritySource {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<AuthorityImportRecord>, AuthorityError>> {
        Box::pin(self.fetch_inner())
    }
}
