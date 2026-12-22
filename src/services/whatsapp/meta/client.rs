use crate::services::whatsapp::{BoxFuture, DownloadedWhatsappMedia, WhatsappClient};
use serde_json::{Value, json};
use std::sync::Arc;
use subtle::ConstantTimeEq;

use super::error::{WhatsappError, WhatsappErrorKind};
use super::ssrf::{validate_media_redirect, validate_meta_media_download_url};
use super::transport::{TransportResponse, WhatsappTransport};
use super::{MAX_MEDIA_BYTES, MAX_REDIRECT_HOPS};

/// Validates a Meta media ID before interpolating it into Graph API URL paths.
pub fn validate_media_id(media_id: &str) -> laravel::Result<()> {
    let valid_len = !media_id.is_empty() && media_id.len() <= 128;
    let valid_chars = media_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid_len || !valid_chars {
        return Err(laravel::abort_with(422, "Invalid WhatsApp media ID"));
    }
    Ok(())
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
        Ok(resp) if (200..300).contains(&resp.status) => ensure_owned(&resp.body, phone_number_id),
        Ok(resp) => Err(graph_error(&resp)),
        Err(err) if matches!(err.kind, WhatsappErrorKind::NetworkDisabled) => Ok(()),
        Err(err) => Err(err),
    }
}

fn ensure_owned(body: &[u8], phone_number_id: &str) -> Result<(), WhatsappError> {
    if owns_phone_number(body, phone_number_id) {
        return Ok(());
    }
    Err(WhatsappError {
        kind: WhatsappErrorKind::InvalidToken { code: 190 },
    })
}

fn owns_phone_number(body: &[u8], phone_number_id: &str) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|json| json.get("id").and_then(Value::as_str).map(|id| id == phone_number_id))
        .unwrap_or(false)
}

fn graph_error(resp: &TransportResponse) -> WhatsappError {
    let json: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
    let err = json.get("error");
    let code = err.and_then(|e| e.get("code")).and_then(Value::as_i64);
    let message = err
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("Graph API error")
        .to_string();
    WhatsappError::from_graph_error(resp.status, code, message)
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

    /// Sends a template message and preserves the typed [`WhatsappError`] so callers can distinguish
    /// timeouts (unconfirmed outcome) from retryable rate limits and permanent rejections.
    pub async fn send_template_detailed(
        &self,
        to_phone: &str,
        template_name: &str,
        language_code: &str,
        body_params: &[String],
    ) -> Result<String, WhatsappError> {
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
        let resp = self.transport.post_json(&url, &self.access_token, &payload).await?;
        Self::parse_message_response(resp)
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
        Box::pin(async move {
            self.send_template_detailed(to_phone, template_name, language_code, body_params)
                .await
                .map_err(|e| laravel::abort_with(502, e.to_string()))
        })
    }

    fn download_media<'a>(&'a self, media_id: &'a str) -> BoxFuture<'a, laravel::Result<DownloadedWhatsappMedia>> {
        let graph_base_url = self.graph_base_url.clone();
        let media_id = media_id.to_string();
        let transport = Arc::clone(&self.transport);
        let token = self.access_token.clone();
        Box::pin(async move {
            validate_media_id(&media_id)?;
            let meta_url = format!("{graph_base_url}/{media_id}");
            download_media_checked(transport.as_ref(), &graph_base_url, &meta_url, &token).await
        })
    }

    fn verify_webhook_token(&self, token: &str) -> bool {
        !self.verify_token.is_empty() && bool::from(self.verify_token.as_bytes().ct_eq(token.as_bytes()))
    }
}

async fn download_media_checked(
    transport: &dyn WhatsappTransport,
    graph_base_url: &str,
    meta_url: &str,
    token: &str,
) -> laravel::Result<DownloadedWhatsappMedia> {
    let (download_url, declared_mime) = fetch_media_metadata(transport, meta_url, token).await?;
    validate_meta_media_download_url(&download_url, graph_base_url)
        .map_err(|e| laravel::abort_with(422, e.to_string()))?;

    let file_resp = fetch_media_bytes(transport, &download_url, token).await?;
    if !(200..300).contains(&file_resp.status) {
        return Err(laravel::abort_with(502, "Failed to download WhatsApp media bytes"));
    }
    if file_resp.body.is_empty() || file_resp.body.len() > MAX_MEDIA_BYTES {
        return Err(laravel::abort_with(422, "WhatsApp media exceeds maximum allowed size"));
    }
    let Some(sniffed) = crate::services::vault::sniff_multimodal_mime(&file_resp.body, Some(&declared_mime)) else {
        return Err(laravel::abort_with(
            422,
            "Unsupported or spoofed WhatsApp media MIME type",
        ));
    };
    Ok(DownloadedWhatsappMedia {
        mime_type: sniffed.to_string(),
        bytes: file_resp.body,
    })
}

async fn fetch_media_metadata(
    transport: &dyn WhatsappTransport,
    meta_url: &str,
    token: &str,
) -> laravel::Result<(String, String)> {
    let meta_resp = transport.get_bytes(meta_url, token).await.map_err(|e| match e.kind {
        WhatsappErrorKind::MediaTooLarge => laravel::abort_with(422, e.to_string()),
        _ => laravel::abort_with(502, e.to_string()),
    })?;
    if !(200..300).contains(&meta_resp.status) {
        return Err(laravel::abort_with(502, "Failed to resolve WhatsApp media URL"));
    }
    let meta_json: Value = serde_json::from_slice(&meta_resp.body)
        .map_err(|_| laravel::abort_with(502, "Invalid WhatsApp media metadata"))?;
    let download_url = meta_json
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| laravel::abort_with(502, "Missing WhatsApp media download URL"))?
        .to_string();
    let declared_mime = meta_json
        .get("mime_type")
        .and_then(Value::as_str)
        .unwrap_or("application/octet-stream")
        .to_string();
    Ok((download_url, declared_mime))
}

async fn fetch_media_bytes(
    transport: &dyn WhatsappTransport,
    initial_url: &str,
    initial_token: &str,
) -> laravel::Result<TransportResponse> {
    let mut current_url = initial_url.to_string();
    let mut current_token = initial_token;
    for hop in 0..=MAX_REDIRECT_HOPS {
        let resp = transport.get_bytes(&current_url, current_token).await.map_err(|e| {
            let status = if matches!(e.kind, WhatsappErrorKind::MediaTooLarge) {
                422
            } else {
                502
            };
            laravel::abort_with(status, e.to_string())
        })?;
        if !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(resp);
        }
        let location = resp
            .location
            .as_deref()
            .ok_or_else(|| laravel::abort_with(502, "WhatsApp media redirect missing Location header"))?;
        let (next_url, same_origin) = validate_media_redirect(&current_url, location, hop)
            .map_err(|e| laravel::abort_with(422, e.to_string()))?;
        if !same_origin {
            current_token = "";
        }
        current_url = next_url;
    }
    Err(laravel::abort_with(502, "WhatsApp media redirect limit exceeded"))
}

#[cfg(test)]
mod tests {
    use super::super::ssrf::validate_media_download_url;
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct RecordingTransport {
        responses: Mutex<VecDeque<Result<TransportResponse, WhatsappError>>>,
        calls: Mutex<Vec<(String, String)>>,
    }

    impl RecordingTransport {
        fn new(responses: Vec<Result<TransportResponse, WhatsappError>>) -> Self {
            Self {
                responses: Mutex::new(responses.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn recorded(&self) -> Vec<(String, String)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl WhatsappTransport for RecordingTransport {
        fn post_json<'a>(
            &'a self,
            _url: &'a str,
            _bearer_token: &'a str,
            _body: &'a Value,
        ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
            Box::pin(async {
                Err(WhatsappError {
                    kind: WhatsappErrorKind::Transport,
                })
            })
        }

        fn get_bytes<'a>(
            &'a self,
            url: &'a str,
            bearer_token: &'a str,
        ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), bearer_token.to_string()));
            let next = self.responses.lock().unwrap().pop_front().unwrap();
            Box::pin(async move { next })
        }
    }

    fn ok_resp(body: Vec<u8>) -> Result<TransportResponse, WhatsappError> {
        Ok(TransportResponse {
            status: 200,
            content_type: Some("application/octet-stream".to_string()),
            location: None,
            body,
        })
    }

    fn redirect_resp(location: &str) -> Result<TransportResponse, WhatsappError> {
        Ok(TransportResponse {
            status: 302,
            content_type: None,
            location: Some(location.to_string()),
            body: Vec::new(),
        })
    }

    fn sample_png() -> Vec<u8> {
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec()
    }

    #[test]
    fn media_url_validation_blocks_http_and_private_or_ip_hosts() {
        for bad in [
            "http://lookaside.fbsbx.com/media/1",
            "https://127.0.0.1/media/1",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.5/internal",
            "https://[::1]/media/1",
            "https://localhost/media/1",
            "https://service.local/media/1",
            "https://metadata.internal/media/1",
            "https://user:pass@lookaside.fbsbx.com/media/1",
        ] {
            assert!(
                validate_media_download_url(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
        assert!(
            validate_media_download_url("https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1").is_ok()
        );
    }

    #[tokio::test]
    async fn cross_origin_redirect_strips_bearer_token() {
        let meta = br#"{"url":"https://lookaside.fbsbx.com/media/1","mime_type":"image/png"}"#.to_vec();
        let transport = Arc::new(RecordingTransport::new(vec![
            ok_resp(meta),
            redirect_resp("https://cdn.example.net/blobs/media1.png"),
            ok_resp(sample_png()),
        ]));
        let client = MetaWhatsappClient::new(
            "https://graph.facebook.com/v21.0",
            "pn-1",
            "secret-waba-token",
            "v",
            transport.clone(),
        );

        let media = client.download_media("media-1").await.expect("download should succeed");
        assert_eq!(media.mime_type, "image/png");
        let calls = transport.recorded();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].1, "secret-waba-token");
        assert_eq!(calls[1].1, "secret-waba-token");
        assert_eq!(calls[2].0, "https://cdn.example.net/blobs/media1.png");
        assert_eq!(calls[2].1, "", "Bearer token must be stripped on cross-origin redirect");
    }

    #[tokio::test]
    async fn download_media_rejects_spoofed_mime_and_oversized_payload() {
        let meta = br#"{"url":"https://lookaside.fbsbx.com/media/2","mime_type":"image/png"}"#.to_vec();
        let transport = Arc::new(RecordingTransport::new(vec![
            ok_resp(meta.clone()),
            ok_resp(b"<html>not a png</html>".to_vec()),
        ]));
        let client = MetaWhatsappClient::new("https://graph.facebook.com/v21.0", "pn-1", "tok", "v", transport);
        assert!(client.download_media("media-2").await.is_err());

        let big_transport = Arc::new(RecordingTransport::new(vec![
            ok_resp(meta),
            ok_resp(vec![0u8; MAX_MEDIA_BYTES + 1]),
        ]));
        let big_client = MetaWhatsappClient::new("https://graph.facebook.com/v21.0", "pn-1", "tok", "v", big_transport);
        assert!(big_client.download_media("media-3").await.is_err());
    }

    #[tokio::test]
    async fn redirect_to_private_or_http_host_is_blocked() {
        let meta = br#"{"url":"https://lookaside.fbsbx.com/media/4","mime_type":"image/png"}"#.to_vec();
        let transport = Arc::new(RecordingTransport::new(vec![
            ok_resp(meta),
            redirect_resp("https://169.254.169.254/latest/meta-data/"),
        ]));
        let client = MetaWhatsappClient::new(
            "https://graph.facebook.com/v21.0",
            "pn-1",
            "tok",
            "v",
            transport.clone(),
        );
        assert!(client.download_media("media-4").await.is_err());
        assert_eq!(transport.recorded().len(), 2);
    }

    #[tokio::test]
    async fn download_media_rejects_invalid_media_id_and_untrusted_hop0_host() {
        let transport = Arc::new(RecordingTransport::new(vec![]));
        let client = MetaWhatsappClient::new(
            "https://graph.facebook.com/v21.0",
            "pn-1",
            "secret-tok",
            "v",
            transport.clone(),
        );
        let too_long = "a".repeat(129);
        for bad_id in ["", "../etc/passwd", "123?x=1", "bad id", "a/b", too_long.as_str()] {
            let err = client.download_media(bad_id).await.unwrap_err();
            assert_eq!(err.status().as_u16(), 422, "expected 422 for media_id {bad_id:?}");
        }
        assert!(transport.recorded().is_empty());

        let evil_meta = br#"{"url":"https://evil.example.com/steal-token","mime_type":"image/png"}"#.to_vec();
        let transport = Arc::new(RecordingTransport::new(vec![ok_resp(evil_meta)]));
        let client = MetaWhatsappClient::new(
            "https://graph.facebook.com/v21.0",
            "pn-1",
            "secret-tok",
            "v",
            transport.clone(),
        );
        let err = client.download_media("valid_media-123").await.unwrap_err();
        assert_eq!(err.status().as_u16(), 422);
        assert_eq!(transport.recorded().len(), 1, "must not send bearer token to evil host");
    }
}
