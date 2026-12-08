use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use laravel::http::client::reqwest;
use laravel::http::client::reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use super::{BoxFuture, DownloadedWhatsappMedia, WhatsappClient};

const DEFAULT_TIMEOUT_SECS: u64 = 15;
pub const MAX_MEDIA_BYTES: usize = 16 * 1024 * 1024;

/// Buffers chunks into `out` up to `max_bytes`, aborting immediately if exceeded.
pub fn push_capped_chunk(out: &mut Vec<u8>, chunk: &[u8], max_bytes: usize, status: u16) -> Result<(), WhatsappError> {
    if out.len().saturating_add(chunk.len()) > max_bytes {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status,
                code: None,
                message: "Media exceeds maximum allowed size".to_string(),
            },
        });
    }
    out.extend_from_slice(chunk);
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsappErrorKind {
    RateLimited {
        code: i64,
        retry_after_secs: u64,
    },
    WindowExpired {
        code: i64,
    },
    InvalidToken {
        code: i64,
    },
    Undeliverable {
        code: i64,
    },
    NetworkDisabled,
    Transport,
    ApiError {
        status: u16,
        code: Option<i64>,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsappError {
    pub kind: WhatsappErrorKind,
}

impl WhatsappError {
    pub fn from_graph_error(status: u16, code: Option<i64>, message: String) -> Self {
        let kind = match code {
            Some(130429) => WhatsappErrorKind::RateLimited {
                code: 130429,
                retry_after_secs: 5,
            },
            Some(131056) => WhatsappErrorKind::RateLimited {
                code: 131056,
                retry_after_secs: 15,
            },
            Some(131047) => WhatsappErrorKind::WindowExpired { code: 131047 },
            Some(190) => WhatsappErrorKind::InvalidToken { code: 190 },
            Some(131026) => WhatsappErrorKind::Undeliverable { code: 131026 },
            _ if status == 429 => WhatsappErrorKind::RateLimited {
                code: code.unwrap_or(429),
                retry_after_secs: 10,
            },
            _ => WhatsappErrorKind::ApiError { status, code, message },
        };
        Self { kind }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            WhatsappErrorKind::RateLimited { .. } | WhatsappErrorKind::Transport
        )
    }

    pub fn backoff_seconds(&self, attempt: u32) -> u64 {
        match self.kind {
            WhatsappErrorKind::RateLimited { retry_after_secs, .. } => {
                retry_after_secs.saturating_mul(1_u64 << attempt.min(5))
            }
            WhatsappErrorKind::Transport => 5_u64.saturating_mul(1_u64 << attempt.min(4)),
            _ => 0,
        }
    }

    pub fn code_label(&self) -> &'static str {
        match self.kind {
            WhatsappErrorKind::RateLimited { code: 130429, .. } => "130429",
            WhatsappErrorKind::RateLimited { code: 131056, .. } => "131056",
            WhatsappErrorKind::RateLimited { .. } => "429",
            WhatsappErrorKind::WindowExpired { .. } => "131047",
            WhatsappErrorKind::InvalidToken { .. } => "190",
            WhatsappErrorKind::Undeliverable { .. } => "131026",
            WhatsappErrorKind::NetworkDisabled => "network_disabled",
            WhatsappErrorKind::Transport => "transport",
            WhatsappErrorKind::ApiError { .. } => "api_error",
        }
    }
}

impl fmt::Display for WhatsappError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            WhatsappErrorKind::RateLimited { code, retry_after_secs } => {
                write!(f, "WhatsApp rate limit ({code}); retry after {retry_after_secs}s")
            }
            WhatsappErrorKind::WindowExpired { code } => {
                write!(f, "WhatsApp 24h customer service window expired ({code})")
            }
            WhatsappErrorKind::InvalidToken { code } => {
                write!(f, "WhatsApp access token invalid or expired ({code})")
            }
            WhatsappErrorKind::Undeliverable { code } => {
                write!(f, "WhatsApp message undeliverable ({code})")
            }
            WhatsappErrorKind::NetworkDisabled => {
                write!(f, "WhatsApp network transport is disabled in testing")
            }
            WhatsappErrorKind::Transport => write!(f, "WhatsApp HTTP transport error"),
            WhatsappErrorKind::ApiError { status, code, message } => {
                write!(f, "WhatsApp Graph API error {status} ({code:?}): {message}")
            }
        }
    }
}

impl std::error::Error for WhatsappError {}

#[derive(Clone, Debug)]
pub struct TransportResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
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
    let mut auth = HeaderValue::from_str(&format!("Bearer {bearer_token}")).map_err(|_| WhatsappError {
        kind: WhatsappErrorKind::InvalidToken { code: 190 },
    })?;
    auth.set_sensitive(true);
    headers.insert(AUTHORIZATION, auth);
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
            let bytes = resp.bytes().await.map_err(|_| WhatsappError {
                kind: WhatsappErrorKind::Transport,
            })?;
            Ok(TransportResponse {
                status,
                content_type,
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
            let mut resp = client
                .get(url)
                .headers(headers)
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
            if let Some(len) = resp.content_length()
                && len > MAX_MEDIA_BYTES as u64
            {
                return Err(WhatsappError {
                    kind: WhatsappErrorKind::ApiError {
                        status,
                        code: None,
                        message: "Media exceeds maximum allowed size".to_string(),
                    },
                });
            }
            let mut buf = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(|_| WhatsappError {
                kind: WhatsappErrorKind::Transport,
            })? {
                push_capped_chunk(&mut buf, &chunk, MAX_MEDIA_BYTES, status)?;
            }
            Ok(TransportResponse {
                status,
                content_type,
                body: buf,
            })
        })
    }
}

/// Verifies that `phone_number_id` belongs to `access_token` via Graph API `GET /{phone_number_id}?fields=id`.
/// Returns `Ok(())` when `NoNetworkWhatsappTransport` is active in tests.
pub async fn verify_phone_number_ownership(
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
    phone_number_id: &str,
    access_token: &str,
) -> Result<(), WhatsappError> {
    let base = graph_base_url.trim_end_matches('/');
    let url = format!("{base}/{phone_number_id}?fields=id");
    match transport.get_bytes(&url, access_token).await {
        Ok(resp) if (200..300).contains(&resp.status) => {
            let matched = serde_json::from_slice::<Value>(&resp.body)
                .ok()
                .and_then(|json| json.get("id").and_then(Value::as_str).map(|id| id == phone_number_id))
                .unwrap_or(false);
            if !matched {
                return Err(WhatsappError {
                    kind: WhatsappErrorKind::InvalidToken { code: 190 },
                });
            }
            Ok(())
        }
        Ok(resp) => {
            let json: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
            let err = json.get("error");
            let code = err.and_then(|e| e.get("code")).and_then(Value::as_i64);
            let message = err
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Graph API error")
                .to_string();
            Err(WhatsappError::from_graph_error(resp.status, code, message))
        }
        Err(err) if matches!(err.kind, WhatsappErrorKind::NetworkDisabled) => Ok(()),
        Err(err) => Err(err),
    }
}

#[derive(Clone)]
pub struct MetaWhatsappClient {
    graph_base_url: String,
    phone_number_id: String,
    access_token: String,
    verify_token: String,
    transport: Arc<dyn WhatsappTransport>,
}

impl MetaWhatsappClient {
    pub fn new(
        graph_base_url: impl Into<String>,
        phone_number_id: impl Into<String>,
        access_token: impl Into<String>,
        verify_token: impl Into<String>,
        transport: Arc<dyn WhatsappTransport>,
    ) -> Self {
        Self {
            graph_base_url: graph_base_url.into().trim_end_matches('/').to_string(),
            phone_number_id: phone_number_id.into(),
            access_token: access_token.into(),
            verify_token: verify_token.into(),
            transport,
        }
    }

    fn parse_message_response(resp: TransportResponse) -> Result<String, WhatsappError> {
        let json: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
        if !(200..300).contains(&resp.status) {
            let err = json.get("error");
            let code = err.and_then(|e| e.get("code")).and_then(Value::as_i64);
            let message = err
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Graph API error")
                .to_string();
            return Err(WhatsappError::from_graph_error(resp.status, code, message));
        }
        let wamid = json
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Ok(wamid)
    }
}

impl WhatsappClient for MetaWhatsappClient {
    fn send_text<'a>(&'a self, to_phone: &'a str, body: &'a str) -> BoxFuture<'a, laravel::Result<String>> {
        let url = format!("{}/{}/messages", self.graph_base_url, self.phone_number_id);
        let payload = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to_phone,
            "type": "text",
            "text": {
                "preview_url": false,
                "body": body,
            }
        });
        let transport = Arc::clone(&self.transport);
        let token = self.access_token.clone();
        Box::pin(async move {
            let resp = transport
                .post_json(&url, &token, &payload)
                .await
                .map_err(|e| laravel::abort_with(502, e.to_string()))?;
            Self::parse_message_response(resp).map_err(|e| laravel::abort_with(502, e.to_string()))
        })
    }

    fn send_template<'a>(
        &'a self,
        to_phone: &'a str,
        template_name: &'a str,
        language_code: &'a str,
        body_params: &'a [String],
    ) -> BoxFuture<'a, laravel::Result<String>> {
        let url = format!("{}/{}/messages", self.graph_base_url, self.phone_number_id);
        let parameters: Vec<Value> = body_params
            .iter()
            .map(|p| json!({ "type": "text", "text": p }))
            .collect();
        let components = if parameters.is_empty() {
            Vec::new()
        } else {
            vec![json!({ "type": "body", "parameters": parameters })]
        };
        let payload = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to_phone,
            "type": "template",
            "template": {
                "name": template_name,
                "language": { "code": language_code },
                "components": components,
            }
        });
        let transport = Arc::clone(&self.transport);
        let token = self.access_token.clone();
        Box::pin(async move {
            let resp = transport
                .post_json(&url, &token, &payload)
                .await
                .map_err(|e| laravel::abort_with(502, e.to_string()))?;
            Self::parse_message_response(resp).map_err(|e| laravel::abort_with(502, e.to_string()))
        })
    }

    fn download_media<'a>(&'a self, media_id: &'a str) -> BoxFuture<'a, laravel::Result<DownloadedWhatsappMedia>> {
        let meta_url = format!("{}/{}", self.graph_base_url, media_id);
        let transport = Arc::clone(&self.transport);
        let token = self.access_token.clone();
        Box::pin(async move {
            let meta_resp = transport
                .get_bytes(&meta_url, &token)
                .await
                .map_err(|e| laravel::abort_with(502, e.to_string()))?;
            if !(200..300).contains(&meta_resp.status) {
                return Err(laravel::abort_with(502, "Failed to resolve WhatsApp media URL"));
            }
            let meta_json: Value = serde_json::from_slice(&meta_resp.body)
                .map_err(|_| laravel::abort_with(502, "Invalid WhatsApp media metadata"))?;
            let download_url = meta_json
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| laravel::abort_with(502, "Missing WhatsApp media download URL"))?;
            let mime_type = meta_json
                .get("mime_type")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream")
                .to_string();

            let file_resp = transport
                .get_bytes(download_url, &token)
                .await
                .map_err(|e| laravel::abort_with(502, e.to_string()))?;
            if !(200..300).contains(&file_resp.status) {
                return Err(laravel::abort_with(502, "Failed to download WhatsApp media bytes"));
            }
            Ok(DownloadedWhatsappMedia {
                mime_type,
                bytes: file_resp.body,
            })
        })
    }

    fn verify_webhook_token(&self, token: &str) -> bool {
        !self.verify_token.is_empty() && bool::from(self.verify_token.as_bytes().ct_eq(token.as_bytes()))
    }
}
