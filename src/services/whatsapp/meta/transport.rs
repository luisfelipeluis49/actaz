use crate::services::whatsapp::BoxFuture;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, LOCATION};
use serde_json::Value;
use std::net::IpAddr;
use std::time::Duration;

use super::error::{WhatsappError, WhatsappErrorKind, push_capped_chunk};
use super::{DEFAULT_TIMEOUT_SECS, MAX_MEDIA_BYTES, MAX_REDIRECT_HOPS};

#[derive(Clone, Debug)]
pub struct TransportResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

fn is_public_https_host(host: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    let bare = normalized.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return false;
    }
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
        || !normalized.contains('.')
    {
        return false;
    }
    true
}

/// Validates a WhatsApp media download URL: HTTPS only, no credentials, no IP/loopback/local/internal hosts.
pub fn validate_media_download_url(raw_url: &str) -> Result<Url, WhatsappError> {
    let url = Url::parse(raw_url).map_err(|_| WhatsappError {
        kind: WhatsappErrorKind::ApiError {
            status: 422,
            code: None,
            message: "Invalid WhatsApp media download URL".to_string(),
        },
    })?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status: 422,
                code: None,
                message: "WhatsApp media download URL must use HTTPS without credentials".to_string(),
            },
        });
    }
    let Some(host) = url.host_str() else {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status: 422,
                code: None,
                message: "WhatsApp media download URL missing host".to_string(),
            },
        });
    };
    if !is_public_https_host(host) {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status: 422,
                code: None,
                message: "WhatsApp media download URL host is not allowed".to_string(),
            },
        });
    }
    Ok(url)
}

/// Validates a redirect hop for media downloads, returning `(next_url, same_origin)`.
pub fn validate_media_redirect(
    current_url: &str,
    location: &str,
    hop_count: usize,
) -> Result<(String, bool), WhatsappError> {
    if hop_count >= MAX_REDIRECT_HOPS {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status: 502,
                code: None,
                message: "WhatsApp media redirect limit exceeded".to_string(),
            },
        });
    }
    let current = validate_media_download_url(current_url)?;
    let joined = current.join(location).map_err(|_| WhatsappError {
        kind: WhatsappErrorKind::ApiError {
            status: 422,
            code: None,
            message: "Invalid WhatsApp media redirect target".to_string(),
        },
    })?;
    let next = validate_media_download_url(joined.as_str())?;
    let same_origin = current.scheme() == next.scheme()
        && current.host_str().map(str::to_ascii_lowercase) == next.host_str().map(str::to_ascii_lowercase)
        && current.port_or_known_default() == next.port_or_known_default();
    Ok((next.to_string(), same_origin))
}

pub trait WhatsappTransport: Send + Sync {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        bearer_token: &'a str,
        body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>>;

    fn get_bytes<'a>(
        &'a self,
        url: &'a str,
        bearer_token: &'a str,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>>;
}

/// Fail-closed transport used in `testing` env so tests never reach the network.
#[derive(Clone, Default)]
pub struct NoNetworkWhatsappTransport;

impl WhatsappTransport for NoNetworkWhatsappTransport {
    fn post_json<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
        _body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        Box::pin(async {
            Err(WhatsappError {
                kind: WhatsappErrorKind::NetworkDisabled,
            })
        })
    }

    fn get_bytes<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        Box::pin(async {
            Err(WhatsappError {
                kind: WhatsappErrorKind::NetworkDisabled,
            })
        })
    }
}

/// Production `reqwest` transport with redirects disabled and sensitive Authorization headers.
pub struct ReqwestWhatsappTransport {
    client: reqwest::Client,
}

impl ReqwestWhatsappTransport {
    pub fn new() -> laravel::Result<Self> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .build()
            .map_err(|_| laravel::abort_with(500, "Failed to initialize WhatsApp HTTP client"))?;
        Ok(Self { client })
    }
}

fn auth_headers(bearer_token: &str, is_json: bool) -> Result<HeaderMap, WhatsappError> {
    let mut headers = HeaderMap::new();
    if !bearer_token.is_empty() {
        let mut auth = HeaderValue::from_str(&format!("Bearer {bearer_token}")).map_err(|_| WhatsappError {
            kind: WhatsappErrorKind::InvalidToken { code: 190 },
        })?;
        auth.set_sensitive(true);
        headers.insert(AUTHORIZATION, auth);
    }
    if is_json {
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    }
    Ok(headers)
}

impl WhatsappTransport for ReqwestWhatsappTransport {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        bearer_token: &'a str,
        body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        let client = self.client.clone();
        Box::pin(async move {
            let headers = auth_headers(bearer_token, true)?;
            let resp = client
                .post(url)
                .headers(headers)
                .json(body)
                .send()
                .await
                .map_err(|_| WhatsappError {
                    kind: WhatsappErrorKind::Transport,
                })?;
            let status = resp.status().as_u16();
            let content_type = resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let location = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let bytes = resp.bytes().await.map_err(|_| WhatsappError {
                kind: WhatsappErrorKind::Transport,
            })?;
            Ok(TransportResponse {
                status,
                content_type,
                location,
                body: bytes.to_vec(),
            })
        })
    }

    fn get_bytes<'a>(
        &'a self,
        url: &'a str,
        bearer_token: &'a str,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        let client = self.client.clone();
        Box::pin(async move {
            let headers = auth_headers(bearer_token, false)?;
            let resp = client
                .get(url)
                .headers(headers)
                .send()
                .await
                .map_err(|_| transport_error())?;
            read_capped(resp).await
        })
    }
}

fn transport_error() -> WhatsappError {
    WhatsappError {
        kind: WhatsappErrorKind::Transport,
    }
}

/// Reads the body in chunks, refusing media larger than `MAX_MEDIA_BYTES`.
async fn read_capped(mut resp: reqwest::Response) -> Result<TransportResponse, WhatsappError> {
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let location = resp
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if resp.content_length().is_some_and(|len| len > MAX_MEDIA_BYTES as u64) {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status,
                code: None,
                message: "Media exceeds maximum allowed size".to_string(),
            },
        });
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| transport_error())? {
        push_capped_chunk(&mut buf, &chunk, MAX_MEDIA_BYTES, status)?;
    }
    Ok(TransportResponse {
        status,
        content_type,
        location,
        body: buf,
    })
}
