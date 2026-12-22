//! Client of the `actaz-pdf` Worker. The token and the document are never logged.

use std::time::Duration;

use laravel::http::client::reqwest::header::{AUTHORIZATION, HeaderValue};
use laravel::http::client::reqwest::{Client, Response, StatusCode, Url, redirect::Policy};

use super::{Page, PdfFuture, PdfRenderer, too_large, unavailable};
use crate::config::services::Pdf;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For all attempts together: a person waits for the answer.
const DEADLINE: Duration = Duration::from_secs(30);
/// Waits before the second and the third attempt.
const RETRY_AFTER: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(1200)];
const MAX_FILE: usize = 25 * 1024 * 1024;

const NOT_SET: &str = "PDF_SERVICE_URL and PDF_SERVICE_TOKEN are not both set";
const NOT_SAFE: &str = "PDF_SERVICE_URL must be an https address (http only on this machine) without user, path or query, \
    and PDF_SERVICE_TOKEN plain text";

/// Draws pages in the Worker, or keeps the reason why it cannot. The reason is logged when a PDF is asked for: logging
/// starts only after services are registered.
pub struct PdfService(Result<Endpoint, &'static str>);

struct Endpoint {
    client: Client,
    url: Url,
    bearer: HeaderValue,
    deadline: Duration,
}

impl PdfService {
    /// Used in tests that do not inject a renderer, so no test can reach the network.
    pub fn disabled() -> Self {
        Self(Err(NOT_SET))
    }

    pub fn new(config: &Pdf) -> Self {
        let (Some(url), Some(token)) = (filled(&config.url), filled(&config.token)) else {
            return Self::disabled();
        };
        Self(Endpoint::new(url, token).ok_or(NOT_SAFE))
    }
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

impl Endpoint {
    fn new(base: &str, token: &str) -> Option<Self> {
        let url = Url::parse(base).ok()?;
        let plain = url.username().is_empty() && url.password().is_none();
        if !plain || url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && local) {
            return None;
        }
        let mut bearer = HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
        bearer.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .ok()?;
        Some(Self {
            client,
            url: url.join("/render").ok()?,
            bearer,
            deadline: DEADLINE,
        })
    }

    async fn draw(&self, page: &Page) -> laravel::Result<Vec<u8>> {
        tokio::time::timeout(self.deadline, self.attempts(page))
            .await
            .unwrap_or_else(|_| Err(unavailable("timeout")))
    }

    /// Drawing changes nothing, so a busy or restarting service is asked again.
    async fn attempts(&self, page: &Page) -> laravel::Result<Vec<u8>> {
        for wait in RETRY_AFTER {
            match self.send(page).await? {
                response if is_temporary(response.status()) => tokio::time::sleep(wait).await,
                response => return read(response).await,
            }
        }
        read(self.send(page).await?).await
    }

    async fn send(&self, page: &Page) -> laravel::Result<Response> {
        let request = self
            .client
            .post(self.url.clone())
            .header(AUTHORIZATION, self.bearer.clone());
        request.json(page).send().await.map_err(|_| unavailable("network"))
    }
}

/// 503 is also what Cloudflare answers when a request goes over its CPU or memory limit.
fn is_temporary(status: StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 502 | 503 | 504)
}

async fn read(mut response: Response) -> laravel::Result<Vec<u8>> {
    match response.status() {
        StatusCode::OK => {}
        StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
        status => return Err(unavailable(&format!("http {}", status.as_u16()))),
    }
    let mut file = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable("network"))? {
        if file.len() + chunk.len() > MAX_FILE {
            return Err(unavailable("file too large"));
        }
        file.extend_from_slice(&chunk);
    }
    Ok(file)
}

impl PdfRenderer for PdfService {
    fn draw<'a>(&'a self, page: &'a Page) -> PdfFuture<'a> {
        Box::pin(async move {
            match &self.0 {
                Ok(endpoint) => endpoint.draw(page).await,
                Err(reason) => {
                    tracing::error!(reason, "pdf service is not configured");
                    Err(laravel::abort_with(
                        503,
                        "A geração de PDF não está configurada neste ambiente. Fale com quem administra o sistema.",
                    ))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests;
