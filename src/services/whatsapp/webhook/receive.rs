use crate::config::services::Whatsapp as WhatsappConfig;
use crate::models::WhatsappConnection;
use crate::support::br_phone::normalize_phone;
use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt;
use laravel::db;
use laravel::model::update;
use laravel::time::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use subtle::ConstantTimeEq;

use super::NormalizedWebhookMessage;

pub fn normalize_whatsapp_phone(raw: &str) -> String {
    if let Some(normalized) = normalize_phone(raw) {
        return normalized;
    }
    raw.chars().filter(char::is_ascii_digit).collect()
}

pub fn phone_hash_for_firm(firm_id: i64, normalized_phone: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(firm_id.to_string().as_bytes());
    hasher.update(b":");
    hasher.update(normalized_phone.as_bytes());
    hex::encode(hasher.finalize())
}

pub async fn verify_challenge(mode: &str, token: &str, fallback_token: Option<&str>) -> laravel::Result<bool> {
    if mode != "subscribe" || token.is_empty() {
        return Ok(false);
    }

    let connections = WhatsappConnection::query().get().await?;
    for conn in connections {
        let expected = conn.verify_token_encrypted.as_str();
        if !expected.is_empty() && bool::from(expected.as_bytes().ct_eq(token.as_bytes())) {
            return Ok(true);
        }
    }

    if let Some(fallback) = fallback_token.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(bool::from(fallback.as_bytes().ct_eq(token.as_bytes())));
    }

    Ok(false)
}

pub fn verify_signature(app_secret: &str, signature_header: Option<&str>, raw_body: &[u8]) -> bool {
    let secret = app_secret.trim();
    if secret.is_empty() {
        return false;
    }
    let Some(header) = signature_header else {
        return false;
    };
    let Some(hex_sig) = header.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(hex_sig.trim()) else {
        return false;
    };

    let Ok(mut mac) = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(raw_body);
    let expected = mac.finalize().into_bytes();
    if provided.len() != expected.len() {
        return false;
    }
    bool::from(provided.as_slice().ct_eq(expected.as_slice()))
}

/// Validates signature, persists idempotent `whatsapp_webhook_events`, and returns affected `firm_id`s.
pub async fn receive_webhook(
    raw_body: &[u8],
    signature_header: Option<&str>,
    config: &WhatsappConfig,
) -> laravel::Result<Vec<i64>> {
    let secret = config.app_secret.as_deref().unwrap_or("");
    if !verify_signature(secret, signature_header, raw_body) {
        return Err(laravel::abort(401));
    }

    let payload: Value = serde_json::from_slice(raw_body).map_err(|_| laravel::abort(400))?;
    let Some(entries) = payload.get("entry").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let now = laravel::now();
    let mut firm_ids = HashSet::new();

    for entry in entries {
        let Some(changes) = entry.get("changes").and_then(Value::as_array) else {
            continue;
        };
        for change in changes {
            let Some(value) = change.get("value") else {
                continue;
            };
            let Some(phone_number_id) = value
                .get("metadata")
                .and_then(|m| m.get("phone_number_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };

            let Some(mut conn) = WhatsappConnection::query()
                .filter(WhatsappConnection::phone_number_id.eq(phone_number_id))
                .first()
                .await?
            else {
                tracing::warn!(
                    phone_number_id = %phone_number_id,
                    "whatsapp webhook received for unknown phone_number_id"
                );
                continue;
            };

            if conn.status == "disconnected" {
                tracing::warn!(
                    firm_id = conn.firm_id,
                    phone_number_id = %phone_number_id,
                    "whatsapp webhook ignored for disconnected firm connection"
                );
                continue;
            }

            let firm_id = conn.firm_id;
            update!(conn {
                last_webhook_at: Some(now.clone()),
            })
            .await?;

            let mut profile_names = std::collections::HashMap::<String, String>::new();
            if let Some(contacts) = value.get("contacts").and_then(Value::as_array) {
                for c in contacts {
                    if let (Some(wa_id), Some(name)) = (
                        c.get("wa_id").and_then(Value::as_str),
                        c.get("profile").and_then(|p| p.get("name")).and_then(Value::as_str),
                    ) {
                        profile_names.insert(wa_id.to_string(), name.to_string());
                    }
                }
            }

            let Some(messages) = value.get("messages").and_then(Value::as_array) else {
                continue;
            };

            for msg in messages {
                let Some(wamid) = msg.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let Some(from) = msg.get("from").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let ts_secs = msg
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| msg.get("timestamp").and_then(Value::as_i64))
                    .unwrap_or_else(|| now.timestamp().as_second());

                let msg_type = msg.get("type").and_then(Value::as_str).unwrap_or("text");
                let body = match msg_type {
                    "text" => msg
                        .get("text")
                        .and_then(|t| t.get("body"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    "button" => msg
                        .get("button")
                        .and_then(|b| b.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("[botão]")
                        .to_string(),
                    "interactive" => msg
                        .get("interactive")
                        .and_then(|i| {
                            i.get("button_reply")
                                .or_else(|| i.get("list_reply"))
                                .and_then(|r| r.get("title"))
                        })
                        .and_then(Value::as_str)
                        .unwrap_or("[interação]")
                        .to_string(),
                    other => format!("[mídia: {other}]"),
                };

                let normalized = NormalizedWebhookMessage {
                    wamid: wamid.to_string(),
                    from: from.to_string(),
                    timestamp: ts_secs,
                    message_type: if msg_type == "text" || msg_type == "button" || msg_type == "interactive" {
                        "text".to_string()
                    } else {
                        "media".to_string()
                    },
                    body,
                    profile_name: profile_names.get(from).cloned(),
                };

                let payload_encrypted = crypt::encrypt_string(&serde_json::to_string(&normalized).unwrap_or_default())?;
                let event_ts = Timestamp::from_second(ts_secs).unwrap_or_else(|_| now.timestamp());
                let phone_hash = phone_hash_for_firm(firm_id, &normalize_whatsapp_phone(from));

                let inserted = db::query!(
                    "INSERT INTO whatsapp_webhook_events
                     (firm_id, wamid, phone_number_id, phone_hash, payload_encrypted, event_timestamp, status, attempts, created_at, updated_at)
                     VALUES ({firm_id}, {wamid}, {phone_number_id}, {phone_hash}, {payload_encrypted}, {event_ts}, 'queued', 0, {now}, {now})
                     ON CONFLICT (firm_id, wamid) DO NOTHING
                     RETURNING id"
                )
                .scalar::<i64>()
                .await?;

                if inserted.is_some() {
                    firm_ids.insert(firm_id);
                }
            }
        }
    }

    Ok(firm_ids.into_iter().collect())
}
