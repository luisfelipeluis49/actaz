use crate::services::whatsapp::{BoxFuture, DownloadedWhatsappMedia, WhatsappClient};
use serde_json::{Value, json};
use std::sync::Arc;
use subtle::ConstantTimeEq;

use super::error::{WhatsappError, WhatsappErrorKind};
use super::transport::{TransportResponse, WhatsappTransport};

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
