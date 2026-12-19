//! Caderno sources: DJEN in production, an in-memory ZIP in tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use laravel::http::client;
use laravel::stream::TryStreamExt;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::Value;

use super::error;
use crate::services::agents::BoxFuture;
use crate::services::publications::SourceError;
use crate::services::publications::caderno::CadernoMeta;
use crate::services::publications::rate_limiter::{RateLimiter, parse_remaining};

/// Where cadernos come from: DJEN in production, an in-memory ZIP in tests.
pub trait CadernoSource: Send + Sync {
    fn metadata<'a>(&'a self, tribunal: &'a str, date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>>;

    /// Streams the file into `sink`, chunk by chunk. Stops quietly if the receiver is gone.
    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>>;
}

pub struct DjenCadernoSource {
    base_url: String,
    limiter: Arc<RateLimiter>,
}

impl DjenCadernoSource {
    pub fn new(base_url: impl Into<String>, limiter: Arc<RateLimiter>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            limiter,
        }
    }

    async fn fetch_metadata(&self, tribunal: &str, date: Date) -> Result<CadernoMeta, SourceError> {
        let permit = self.limiter.acquire().await;
        let response = client::get(format!("{}/caderno/{tribunal}/{date}/D", self.base_url))
            .accept_json()
            .timeout(30.seconds())
            .await;
        let Ok(response) = response else {
            permit.record(0, None);
            return Err(error(None, "connection failed"));
        };
        let status = response.status().as_u16();
        permit.record(status, parse_remaining(response.header("x-ratelimit-remaining")));
        if !response.successful() {
            return Err(error(Some(status), "unexpected status"));
        }
        let body = response
            .json::<Value>()
            .map_err(|_| error(Some(status), "invalid JSON"))?;
        Ok(CadernoMeta::parse(&body))
    }

    async fn stream_file(
        &self,
        meta: &CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> Result<(), SourceError> {
        let Some(url) = meta.url.as_deref() else {
            return Err(error(None, "no file"));
        };
        // The presigned URL never reaches an error or a log...
        let Ok(response) = client::get(url).timeout(120.seconds()).stream().await else {
            return Err(error(None, "download failed"));
        };
        let status = response.status().as_u16();
        if !response.successful() {
            return Err(error(Some(status), "download failed"));
        }

        let mut chunks = response.chunks();
        loop {
            let chunk = match chunks.try_next().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => return Ok(()),
                Err(_) => return Err(error(Some(status), "download interrupted")),
            };
            if sink.send(chunk.to_vec()).await.is_err() {
                return Ok(());
            }
        }
    }
}

impl CadernoSource for DjenCadernoSource {
    fn metadata<'a>(&'a self, tribunal: &'a str, date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>> {
        Box::pin(self.fetch_metadata(tribunal, date))
    }

    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>> {
        Box::pin(self.stream_file(meta, sink))
    }
}

/// In-memory cadernos per tribunal, for tests and local development. Never holds real data.
#[derive(Default)]
pub struct FakeCadernoSource {
    files: BTreeMap<String, (CadernoMeta, Vec<u8>)>,
}

impl FakeCadernoSource {
    /// Adds a tribunal's file; `sha256` is what the metadata claims (pass a wrong one to test the check).
    pub fn with_file(mut self, tribunal: &str, zip: Vec<u8>, total: u64, sha256: &str) -> Self {
        let meta = CadernoMeta {
            status: "Processado".to_string(),
            version: 1,
            total,
            size_bytes: Some(zip.len() as u64),
            sha256: Some(sha256.to_string()),
            url: Some(format!("https://example.invalid/{tribunal}.zip")),
        };
        self.files.insert(tribunal.to_string(), (meta, zip));
        self
    }
}

impl CadernoSource for FakeCadernoSource {
    fn metadata<'a>(&'a self, tribunal: &'a str, _date: Date) -> BoxFuture<'a, Result<CadernoMeta, SourceError>> {
        let meta = self
            .files
            .get(tribunal)
            .map(|(meta, _)| meta.clone())
            .unwrap_or(CadernoMeta {
                status: "Sem comunicações".to_string(),
                version: 1,
                ..CadernoMeta::default()
            });
        Box::pin(async move { Ok(meta) })
    }

    fn download<'a>(
        &'a self,
        meta: &'a CadernoMeta,
        sink: tokio::sync::mpsc::Sender<Vec<u8>>,
    ) -> BoxFuture<'a, Result<(), SourceError>> {
        Box::pin(async move {
            let Some((_, zip)) = self.files.values().find(|(m, _)| m.url == meta.url) else {
                return Err(error(Some(404), "no file"));
            };
            for chunk in zip.chunks(1000) {
                if sink.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
            Ok(())
        })
    }
}
