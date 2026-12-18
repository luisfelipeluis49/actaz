use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::jobs::ProcessWhatsappWebhook;
use crate::services::whatsapp::webhook;

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let (byte, consumed) = decode_byte(bytes, i);
        out.push(byte);
        i += consumed;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The decoded byte at `i` and how many input bytes it used: `+` is a space, `%XX` a hex escape (a malformed
/// or truncated escape stays literal).
fn decode_byte(bytes: &[u8], i: usize) -> (u8, usize) {
    match bytes[i] {
        b'+' => (b' ', 1),
        b'%' if i + 2 < bytes.len() => {
            match ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16)) {
                (Some(h), Some(l)) => (((h << 4) | l) as u8, 3),
                _ => (b'%', 1),
            }
        }
        b => (b, 1),
    }
}

fn query_param(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && percent_decode(k) == key
        {
            return percent_decode(v);
        }
    }
    String::new()
}

/// `GET /webhooks/whatsapp` — Meta Cloud API webhook verification challenge (ADR 0057).
pub async fn verify(config: Section<WhatsappConfig>, request: Request) -> laravel::Result<Response> {
    let raw_query = request.uri().query().unwrap_or("");
    let mode = query_param(raw_query, "hub.mode");
    let token = query_param(raw_query, "hub.verify_token");
    let challenge = query_param(raw_query, "hub.challenge");

    if webhook::verify_challenge(&mode, &token, config.verify_token.as_deref()).await? {
        return Ok(Response::new(challenge).with_header("content-type", "text/plain; charset=utf-8"));
    }
    Err(laravel::abort(403))
}

/// `POST /webhooks/whatsapp` — validates `X-Hub-Signature-256` on raw bytes, persists idempotent inbox, enqueues job.
pub async fn receive(config: Section<WhatsappConfig>, request: Request) -> laravel::Result<Json<Value>> {
    let signature = request.header("x-hub-signature-256").map(str::to_owned);
    let raw_body = request.content().or_abort(400)?;
    let firm_ids = webhook::receive_webhook(raw_body.as_ref(), signature.as_deref(), &config).await?;
    for firm_id in firm_ids {
        ProcessWhatsappWebhook { firm_id }.dispatch().await?;
    }
    Ok(Json(json!({"received": true})))
}
