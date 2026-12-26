use crate::config::services::Whatsapp as WhatsappConfig;
use crate::models::WhatsappConnection;
use crate::support::br_phone::{comparable_phone, international, normalize_phone};
use crate::support::lenient_encrypted::from_outside;
use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt;
use laravel::db;
use laravel::model::update;
use laravel::time::{Timestamp, ZonedDateTime};
use serde_json::Value;
use sha2::Sha256;
use std::collections::{HashMap, HashSet};
use subtle::ConstantTimeEq;

use super::NormalizedWebhookMessage;

/// The form a thread keeps of the number Meta sent, for its hash and every answer: `+55…` for a valid Brazilian number,
/// else only the digits. Meta always sends the country code and never the `+`.
pub fn normalize_whatsapp_phone(raw: &str) -> String {
    international(raw)
        .and_then(|number| normalize_phone(&number))
        .unwrap_or_else(|| digits(raw))
}

/// The number of a sender or a thread, to compare it with [`contact_whatsapp_phone`]. Only `55…` is Brazilian and may
/// get the ninth digit; any other number keeps its own digits (#519).
pub fn sender_whatsapp_phone(raw: &str) -> String {
    international(raw)
        .and_then(|number| comparable_phone(&number))
        .unwrap_or_else(|| digits(raw))
}

/// The number of a contact, typed by people: without a `+` it may be a Brazilian number without the country code.
pub fn contact_whatsapp_phone(typed: &str) -> String {
    comparable_phone(typed).unwrap_or_else(|| digits(typed))
}

/// The number of a sender as a contact keeps it. The `+` tells a foreign number from a typed Brazilian one.
pub fn sender_phone_for_contact(raw: &str) -> Option<String> {
    international(&sender_whatsapp_phone(raw))
}

fn digits(raw: &str) -> String {
    raw.chars().filter(char::is_ascii_digit).collect()
}

pub fn phone_hash_for_firm(firm_id: i64, normalized_phone: &str) -> laravel::Result<String> {
    crate::support::blind_index::whatsapp_phone_index(firm_id, normalized_phone)
}

pub async fn verify_challenge(mode: &str, token: &str, fallback_token: Option<&str>) -> laravel::Result<bool> {
    if mode != "subscribe" || token.is_empty() {
        return Ok(false);
    }

    let connections = WhatsappConnection::query().get().await?;
    for conn in connections {
        // The word of another firm that cannot be read must not stop this one.
        let Ok(Some(expected)) = conn.read_verify_token() else {
            continue;
        };
        if bool::from(expected.as_bytes().ct_eq(token.as_bytes())) {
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
    // With Meta, a row that was saved but never confirmed must not receive the messages of its number.
    let verified_only = config.is_meta_provider();
    let mut firm_ids = HashSet::new();
    let values: Vec<&Value> = entries
        .iter()
        .filter_map(|entry| entry.get("changes").and_then(Value::as_array))
        .flatten()
        .filter_map(|change| change.get("value"))
        .collect();
    for value in values {
        if let Some(firm_id) = persist_change(value, verified_only, &now).await? {
            firm_ids.insert(firm_id);
        }
    }

    Ok(firm_ids.into_iter().collect())
}

fn phone_number_id(value: &Value) -> Option<&str> {
    value
        .get("metadata")
        .and_then(|m| m.get("phone_number_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Persists the messages of one webhook change; returns its firm when at least one event was newly queued.
async fn persist_change(value: &Value, verified_only: bool, now: &ZonedDateTime) -> laravel::Result<Option<i64>> {
    let Some(phone_number_id) = phone_number_id(value) else {
        return Ok(None);
    };
    let Some(firm_id) = touch_connection(phone_number_id, verified_only, now).await? else {
        return Ok(None);
    };
    let Some(messages) = value.get("messages").and_then(Value::as_array) else {
        return Ok(None);
    };
    let profile_names = profile_names(value);
    let mut any_inserted = false;
    for msg in messages {
        let Some(normalized) = normalize_message(msg, now.timestamp().as_second(), &profile_names) else {
            if lacks_phone(msg) {
                mark_unreadable(firm_id, now).await?;
            }
            continue;
        };
        any_inserted |= insert_event(firm_id, phone_number_id, &normalized, now).await?;
    }
    Ok(any_inserted.then_some(firm_id))
}

/// A contact with a WhatsApp username may write without showing a phone number. ActaZ cannot record that message yet,
/// so the page of the connection says that one arrived.
/// <https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids>
fn lacks_phone(msg: &Value) -> bool {
    let has = |key: &str| {
        msg.get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
    };
    has("id") && has("from_user_id") && !has("from")
}

async fn mark_unreadable(firm_id: i64, now: &ZonedDateTime) -> laravel::Result<()> {
    tracing::warn!(firm_id, "whatsapp message without a phone number was not recorded");
    db::query!("UPDATE whatsapp_connections SET unreadable_message_at = {now} WHERE firm_id = {firm_id}")
        .update()
        .await?;
    Ok(())
}

async fn find_routed_connection(
    phone_number_id: &str,
    verified_only: bool,
) -> laravel::Result<Option<WhatsappConnection>> {
    let mut query = WhatsappConnection::query().filter(WhatsappConnection::phone_number_id.eq(phone_number_id));
    if verified_only {
        query = query.filter(WhatsappConnection::number_verified_at.is_not_null());
    }
    query.first().await
}

/// Looks up the firm connection for the phone number and stamps `last_webhook_at`; `None` skips the change.
async fn touch_connection(
    phone_number_id: &str,
    verified_only: bool,
    now: &ZonedDateTime,
) -> laravel::Result<Option<i64>> {
    let Some(mut conn) = find_routed_connection(phone_number_id, verified_only).await? else {
        tracing::warn!("whatsapp webhook received for an unknown or unconfirmed number");
        return Ok(None);
    };

    if conn.status == "disconnected" {
        tracing::warn!(
            firm_id = conn.firm_id,
            phone_number_id = %phone_number_id,
            "whatsapp webhook ignored for disconnected firm connection"
        );
        return Ok(None);
    }

    let firm_id = conn.firm_id;
    update!(conn {
        last_webhook_at: Some(now.clone()),
    })
    .await?;
    Ok(Some(firm_id))
}

fn profile_names(value: &Value) -> HashMap<String, String> {
    let contacts = value.get("contacts").and_then(Value::as_array).into_iter().flatten();
    contacts
        .filter_map(|c| {
            let wa_id = c.get("wa_id").and_then(Value::as_str)?;
            let name = c.get("profile").and_then(|p| p.get("name")).and_then(Value::as_str)?;
            Some((wa_id.to_string(), name.to_string()))
        })
        .collect()
}

fn message_body(msg: &Value, msg_type: &str) -> String {
    match msg_type {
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
    }
}

#[derive(Default)]
struct ExtractedMedia {
    id: Option<String>,
    mime_type: Option<String>,
    filename: Option<String>,
    caption: Option<String>,
}

fn extract_media(msg: &Value, msg_type: &str) -> ExtractedMedia {
    if !matches!(msg_type, "image" | "document" | "audio" | "video" | "sticker") {
        return ExtractedMedia::default();
    }
    let Some(obj) = msg.get(msg_type) else {
        return ExtractedMedia::default();
    };
    let field = |key: &str| {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    ExtractedMedia {
        id: field("id"),
        mime_type: field("mime_type"),
        filename: field("filename"),
        caption: field("caption"),
    }
}

fn normalize_message(
    msg: &Value,
    now_secs: i64,
    profile_names: &HashMap<String, String>,
) -> Option<NormalizedWebhookMessage> {
    let wamid = msg.get("id").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let from = msg.get("from").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let timestamp = msg
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| msg.get("timestamp").and_then(Value::as_i64))
        .unwrap_or(now_secs);
    let msg_type = msg.get("type").and_then(Value::as_str).unwrap_or("text");
    let is_text_like = matches!(msg_type, "text" | "button" | "interactive");
    let media = extract_media(msg, msg_type);
    let mut body = message_body(msg, msg_type);
    if let Some(caption) = &media.caption {
        body = format!("{body} {caption}");
    }
    Some(NormalizedWebhookMessage {
        wamid: wamid.to_string(),
        from: from.to_string(),
        timestamp,
        message_type: if is_text_like { "text" } else { "media" }.to_string(),
        body: from_outside(body),
        profile_name: profile_names.get(from).cloned().map(from_outside),
        media_id: media.id,
        media_mime_type: media.mime_type,
        media_filename: media.filename,
        media_caption: media.caption,
    })
}

/// Inserts the queued event idempotently; `true` when it was new.
async fn insert_event(
    firm_id: i64,
    phone_number_id: &str,
    normalized: &NormalizedWebhookMessage,
    now: &ZonedDateTime,
) -> laravel::Result<bool> {
    let wamid = &normalized.wamid;
    let payload_encrypted = crypt::encrypt_string(&serde_json::to_string(normalized).unwrap_or_default())?;
    let event_ts = Timestamp::from_second(normalized.timestamp).unwrap_or_else(|_| now.timestamp());
    let phone_hash = phone_hash_for_firm(firm_id, &normalize_whatsapp_phone(&normalized.from))?;

    let inserted = db::query!(
        "INSERT INTO whatsapp_webhook_events
         (firm_id, wamid, phone_number_id, phone_hash, payload_encrypted, event_timestamp, status, attempts, created_at, updated_at)
         VALUES ({firm_id}, {wamid}, {phone_number_id}, {phone_hash}, {payload_encrypted}, {event_ts}, 'queued', 0, {now}, {now})
         ON CONFLICT (firm_id, wamid) DO NOTHING
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(inserted.is_some())
}
