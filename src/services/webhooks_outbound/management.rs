use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::str;
use laravel::time::{Dates, Timestamp, ToSpan};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::{OutboundWebhook, record_activity};
use crate::support::key_rotation::rewrap;

use super::is_valid_event;
use super::signing::ROTATION_GRACE_HOURS;
use super::ssrf::validate_webhook_url;

pub fn generate_signing_secret() -> String {
    format!("whsec_{}", str::random(48))
}

pub async fn create_webhook(
    firm_id: i64,
    actor_user_id: i64,
    name: &str,
    url: &str,
    events: &[String],
) -> laravel::Result<(OutboundWebhook, String)> {
    let validated = validate_webhook_url(url).map_err(|msg| field_error("url", &msg))?;
    let canonical_events = validate_events(events)?;
    let secret = generate_signing_secret();

    let webhook = create!(OutboundWebhook {
        firm_id,
        created_by_user_id: actor_user_id,
        name: name.trim().to_string(),
        url: validated.url,
        events: json!(canonical_events),
        signing_secret_encrypted: secret.clone(),
        previous_secret_encrypted: None::<String>,
        previous_secret_expires_at: None::<Timestamp>,
        active: true,
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "outbound_webhook.created",
        Some("outbound_webhook"),
        Some(webhook.id),
        json!({ "events": canonical_events }),
    )
    .await?;
    Ok((webhook, secret))
}

pub async fn update_webhook(
    firm_id: i64,
    actor_user_id: i64,
    webhook_id: i64,
    name: &str,
    url: &str,
    events: &[String],
    active: bool,
) -> laravel::Result<OutboundWebhook> {
    let validated = validate_webhook_url(url).map_err(|msg| field_error("url", &msg))?;
    let canonical_events = validate_events(events)?;
    let trimmed_name = name.trim();
    let events_json = json!(canonical_events);
    let now_ts = laravel::now().timestamp();

    let updated = db::query!(
        "UPDATE outbound_webhooks
         SET name = {trimmed_name}, url = {validated.url}, events = {events_json},
             active = {active}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND id = {webhook_id}
         RETURNING *"
    )
    .select_one_as::<OutboundWebhook>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "outbound_webhook.updated",
        Some("outbound_webhook"),
        Some(updated.id),
        json!({ "active": active, "events": canonical_events }),
    )
    .await?;
    Ok(updated)
}

pub async fn delete_webhook(firm_id: i64, actor_user_id: i64, webhook_id: i64) -> laravel::Result<()> {
    let deleted = db::query!("DELETE FROM outbound_webhooks WHERE firm_id = {firm_id} AND id = {webhook_id}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort(404));
    }
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "outbound_webhook.deleted",
        Some("outbound_webhook"),
        Some(webhook_id),
        json!({}),
    )
    .await?;
    Ok(())
}

pub async fn rotate_secret(
    firm_id: i64,
    actor_user_id: i64,
    webhook_id: i64,
) -> laravel::Result<(OutboundWebhook, String)> {
    let new_secret = generate_signing_secret();
    let new_encrypted = crypt::encrypt_string(&new_secret)?;
    let updated = apply_secret_rotation(firm_id, webhook_id, &new_encrypted).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "outbound_webhook.secret_rotated",
        Some("outbound_webhook"),
        Some(updated.id),
        json!({ "grace_hours": ROTATION_GRACE_HOURS }),
    )
    .await?;
    Ok((updated, new_secret))
}

async fn apply_secret_rotation(firm_id: i64, webhook_id: i64, new_encrypted: &str) -> laravel::Result<OutboundWebhook> {
    let now = laravel::now();
    let now_ts = now.timestamp();
    let grace_until = now.plus(ROTATION_GRACE_HOURS.hours()).timestamp();

    db::transaction(async |tx| {
        let row = tx
            .query("SELECT * FROM outbound_webhooks WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(webhook_id)
            .select_one_as::<OutboundWebhook>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        // A secret that no key opens signs nothing any more: there is no old signature to accept for a while.
        let previous = row
            .signing_secret_encrypted
            .read("outbound_webhooks", row.id)
            .ok()
            .flatten();
        let previous_encrypted = previous.map(|secret| crypt::encrypt_string(secret)).transpose()?;
        tx.query(
            "UPDATE outbound_webhooks
             SET previous_secret_encrypted = $1, previous_secret_expires_at = $2,
                 signing_secret_encrypted = $3, updated_at = $4
             WHERE firm_id = $5 AND id = $6
             RETURNING *",
        )
        .bind(previous_encrypted)
        .bind(grace_until)
        .bind(new_encrypted)
        .bind(now_ts)
        .bind(firm_id)
        .bind(webhook_id)
        .select_one_as::<OutboundWebhook>()
        .await?
        .ok_or_else(|| laravel::abort(404))
    })
    .await
}

#[derive(db::FromRow)]
struct WebhookSecretRow {
    id: i64,
    firm_id: i64,
    signing_secret_encrypted: String,
    previous_secret_encrypted: Option<String>,
}

/// Re-encrypts `outbound_webhooks.signing_secret_encrypted` and `previous_secret_encrypted`
/// during `sealed:rotate-keys` (AGENTS.md §10).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| rotate_encrypted_batches(tx).await).await
}

async fn rotate_encrypted_batches(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, signing_secret_encrypted, previous_secret_encrypted
                 FROM outbound_webhooks WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<WebhookSecretRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rewrap_webhook_secrets(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rewrap_webhook_secrets(tx: &mut db::Transaction<'_>, row: WebhookSecretRow) -> laravel::Result<bool> {
    let primary = rewrap("outbound_webhooks", row.id, Some(&row.signing_secret_encrypted))?;
    let previous = rewrap("outbound_webhooks", row.id, row.previous_secret_encrypted.as_deref())?;
    if primary.is_none() && previous.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE outbound_webhooks
         SET signing_secret_encrypted = COALESCE($1, signing_secret_encrypted),
             previous_secret_encrypted = COALESCE($2, previous_secret_encrypted)
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(primary)
    .bind(previous)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

fn validate_events(events: &[String]) -> laravel::Result<Vec<String>> {
    if events.is_empty() {
        return Err(field_error("events", "Selecione ao menos um evento para o webhook."));
    }
    let mut canonical = Vec::new();
    for raw in events {
        let event = raw.trim();
        if !is_valid_event(event) {
            return Err(field_error("events", &format!("Evento desconhecido: {event}.")));
        }
        if !canonical.iter().any(|e| e == event) {
            canonical.push(event.to_string());
        }
    }
    Ok(canonical)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
