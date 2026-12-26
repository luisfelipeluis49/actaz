use laravel::db;
use laravel::rate_limit::{self, Limit};
use laravel::time::{Dates, ToSpan};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::{
    DELIVERY_STATUS_DELIVERED, DELIVERY_STATUS_FAILED, DELIVERY_STATUS_PENDING, OutboundWebhook,
    OutboundWebhookDelivery, record_activity,
};

use super::is_valid_event;
use super::signing::build_signature_header;
use super::transport::{WebhookHttpRequest, WebhookTransport};

pub const PER_FIRM_DELIVERY_CAP_PER_MINUTE: u32 = 120;
pub const MAX_DELIVERY_ATTEMPTS: i32 = 5;
const WEBHOOKS: &str = "outbound_webhooks";
const UNREADABLE_SECRET: &str = "A chave de assinatura guardada está ilegível. Gere outra chave e envie de novo.";
const RETRY_BACKOFF_MINUTES: [i64; 4] = [1, 5, 15, 60];

/// Enqueues an IDs-only outbound webhook delivery for every active subscriber in `firm_id`.
/// Sealed cases (`is_sealed_case = true`) are unconditionally skipped (Art. 189 CPC).
pub async fn enqueue_event(
    firm_id: i64,
    event_name: &str,
    resource_type: &str,
    resource_id: i64,
    is_sealed_case: bool,
) -> laravel::Result<u64> {
    if is_sealed_case || !is_valid_event(event_name) {
        return Ok(0);
    }
    let webhooks = OutboundWebhook::query()
        .filter(OutboundWebhook::firm_id.eq(firm_id) & OutboundWebhook::active.eq(true))
        .get()
        .await?;
    let mut enqueued = 0;
    for webhook in webhooks.into_iter().filter(|w| w.subscribes_to(event_name)) {
        insert_delivery(firm_id, webhook.id, event_name, resource_type, resource_id).await?;
        enqueued += 1;
    }
    Ok(enqueued)
}

async fn insert_delivery(
    firm_id: i64,
    webhook_id: i64,
    event_name: &str,
    resource_type: &str,
    resource_id: i64,
) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    let delivery_id = uuid::Uuid::new_v4().to_string();
    let payload = json!({
        "event": event_name,
        "delivery_id": delivery_id,
        "firm_id": firm_id,
        "occurred_at": now_ts.to_string(),
        "resource_type": resource_type,
        "resource_id": resource_id,
    });
    db::query!(
        "INSERT INTO outbound_webhook_deliveries
            (firm_id, webhook_id, event_name, delivery_id, payload, status, attempts, max_attempts, next_attempt_at, created_at, updated_at)
         VALUES
            ({firm_id}, {webhook_id}, {event_name}, {delivery_id}::uuid, {payload}, {DELIVERY_STATUS_PENDING}, 0, {MAX_DELIVERY_ATTEMPTS}, {now_ts}, {now_ts}, {now_ts})"
    )
    .statement()
    .await?;
    Ok(())
}

pub async fn redeliver(
    firm_id: i64,
    actor_user_id: i64,
    webhook_id: i64,
    delivery_id: i64,
) -> laravel::Result<OutboundWebhookDelivery> {
    ensure_redeliverable(firm_id, webhook_id, delivery_id).await?;
    let now_ts = laravel::now().timestamp();
    let updated = db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = {DELIVERY_STATUS_PENDING}, attempts = 0, next_attempt_at = {now_ts},
             last_http_status = NULL, last_error = NULL, delivered_at = NULL, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND webhook_id = {webhook_id} AND id = {delivery_id}
         RETURNING *"
    )
    .select_one_as::<OutboundWebhookDelivery>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "outbound_webhook.delivery_redelivered",
        Some("outbound_webhook_delivery"),
        Some(updated.id),
        json!({ "webhook_id": webhook_id }),
    )
    .await?;
    Ok(updated)
}

async fn ensure_redeliverable(firm_id: i64, webhook_id: i64, delivery_id: i64) -> laravel::Result<()> {
    let existing = db::query!(
        "SELECT * FROM outbound_webhook_deliveries
         WHERE firm_id = {firm_id} AND webhook_id = {webhook_id} AND id = {delivery_id}"
    )
    .select_one_as::<OutboundWebhookDelivery>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    if is_delivery_sealed(&existing).await? {
        let mut errors = InvalidInput::new();
        errors.add(
            "delivery".to_string(),
            "Entrega bloqueada: processo em segredo de justiça.".to_string(),
        );
        return Err(errors.into());
    }
    Ok(())
}

pub async fn process_due_deliveries(transport: &dyn WebhookTransport, limit: usize) -> laravel::Result<usize> {
    reap_exhausted_deliveries().await?;
    let mut processed = 0;
    for _ in 0..limit {
        let Some((delivery, webhook)) = claim_next_due().await? else {
            break;
        };
        deliver_claimed(transport, &delivery, &webhook).await?;
        processed += 1;
    }
    Ok(processed)
}

async fn reap_exhausted_deliveries() -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = {DELIVERY_STATUS_FAILED},
             last_error = 'Número máximo de tentativas excedido.',
             updated_at = {now_ts}
         WHERE status = {DELIVERY_STATUS_PENDING}
           AND attempts >= max_attempts
           AND next_attempt_at <= {now_ts}"
    )
    .update()
    .await?;
    Ok(())
}

async fn claim_next_due() -> laravel::Result<Option<(OutboundWebhookDelivery, OutboundWebhook)>> {
    let Some(delivery) = lock_due_delivery().await? else {
        return Ok(None);
    };
    let webhook = OutboundWebhook::query()
        .filter(OutboundWebhook::firm_id.eq(delivery.firm_id) & OutboundWebhook::id.eq(delivery.webhook_id))
        .first()
        .await?;
    let Some(webhook) = webhook else {
        mark_failed(
            delivery.firm_id,
            delivery.id,
            delivery.attempts,
            None,
            "Webhook removido.",
        )
        .await?;
        return Ok(None);
    };
    Ok(Some((delivery, webhook)))
}

async fn lock_due_delivery() -> laravel::Result<Option<OutboundWebhookDelivery>> {
    let now = laravel::now();
    let now_ts = now.timestamp();
    let lease_until = now.plus(2.minutes()).timestamp();

    db::transaction(async |tx| {
        let Some(row) = tx
            .query(
                "SELECT * FROM outbound_webhook_deliveries
                 WHERE status = 'pending' AND attempts < max_attempts AND next_attempt_at <= $1
                 ORDER BY next_attempt_at ASC, id ASC
                 LIMIT 1
                 FOR UPDATE SKIP LOCKED",
            )
            .bind(now_ts)
            .select_one_as::<OutboundWebhookDelivery>()
            .await?
        else {
            return Ok(None);
        };
        tx.query(
            "UPDATE outbound_webhook_deliveries
             SET attempts = attempts + 1, next_attempt_at = $1, updated_at = $2
             WHERE firm_id = $3 AND id = $4
             RETURNING *",
        )
        .bind(lease_until)
        .bind(now_ts)
        .bind(row.firm_id)
        .bind(row.id)
        .select_one_as::<OutboundWebhookDelivery>()
        .await
    })
    .await
}

async fn deliver_claimed(
    transport: &dyn WebhookTransport,
    delivery: &OutboundWebhookDelivery,
    webhook: &OutboundWebhook,
) -> laravel::Result<()> {
    if !webhook.active {
        return mark_failed(
            delivery.firm_id,
            delivery.id,
            delivery.attempts,
            None,
            "Webhook desativado.",
        )
        .await;
    }
    if is_delivery_sealed(delivery).await? {
        return mark_failed(
            delivery.firm_id,
            delivery.id,
            delivery.attempts,
            None,
            "Entrega bloqueada: processo em segredo de justiça.",
        )
        .await;
    }
    let cap_key = format!("outbound-webhook:firm:{}", delivery.firm_id);
    if rate_limit::attempt(&cap_key, Limit::per_minute(PER_FIRM_DELIVERY_CAP_PER_MINUTE))
        .await?
        .is_err()
    {
        return defer_rate_limited(delivery.firm_id, delivery.id, delivery.attempts).await;
    }
    dispatch_delivery(transport, delivery, webhook).await
}

async fn dispatch_delivery(
    transport: &dyn WebhookTransport,
    delivery: &OutboundWebhookDelivery,
    webhook: &OutboundWebhook,
) -> laravel::Result<()> {
    let Ok(secret) = webhook.signing_secret_encrypted.read(WEBHOOKS, webhook.id) else {
        let (firm_id, id) = (delivery.firm_id, delivery.id);
        return mark_failed(firm_id, id, delivery.attempts, None, UNREADABLE_SECRET).await;
    };
    let secret = secret.map(String::as_str).unwrap_or_default();
    let request = build_http_request(delivery, webhook, secret)?;
    match transport.post(request).await {
        Ok(resp) if (200..300).contains(&resp.status) => {
            mark_delivered(delivery.firm_id, delivery.id, delivery.attempts, i32::from(resp.status)).await
        }
        Ok(resp) => {
            let msg = format!("HTTP {}", resp.status);
            schedule_retry_or_fail(delivery, Some(i32::from(resp.status)), &msg).await
        }
        Err(err) => schedule_retry_or_fail(delivery, None, &err.0).await,
    }
}

async fn is_delivery_sealed(delivery: &OutboundWebhookDelivery) -> laravel::Result<bool> {
    let Some(resource_type) = delivery
        .payload
        .get("resource_type")
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(false);
    };
    let Some(resource_id) = delivery.payload.get("resource_id").and_then(serde_json::Value::as_i64) else {
        return Ok(false);
    };
    is_resource_sealed(delivery.firm_id, resource_type, resource_id).await
}

pub async fn is_resource_sealed(firm_id: i64, resource_type: &str, resource_id: i64) -> laravel::Result<bool> {
    let sealed: Option<bool> = match resource_type {
        "legal_case" => {
            db::query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {resource_id}")
                .scalar()
                .await?
        }
        "deadline" => {
            db::query!(
                "SELECT lc.is_sealed FROM deadlines d
                 JOIN legal_cases lc ON lc.id = d.legal_case_id AND lc.firm_id = d.firm_id
                 WHERE d.firm_id = {firm_id} AND d.id = {resource_id}"
            )
            .scalar()
            .await?
        }
        "hearing" => {
            db::query!(
                "SELECT lc.is_sealed FROM hearings h
                 JOIN legal_cases lc ON lc.id = h.legal_case_id AND lc.firm_id = h.firm_id
                 WHERE h.firm_id = {firm_id} AND h.id = {resource_id}"
            )
            .scalar()
            .await?
        }
        "publication" => {
            db::query!(
                "SELECT (COALESCE(lc.is_sealed, false) OR p.sealed_content IS NOT NULL)
                 FROM publications p
                 LEFT JOIN legal_cases lc ON lc.id = p.legal_case_id AND lc.firm_id = p.firm_id
                 WHERE p.firm_id = {firm_id} AND p.id = {resource_id}"
            )
            .scalar()
            .await?
        }
        _ => None,
    };
    Ok(sealed.unwrap_or(false))
}

fn build_http_request(
    delivery: &OutboundWebhookDelivery,
    webhook: &OutboundWebhook,
    secret: &str,
) -> laravel::Result<WebhookHttpRequest> {
    let now_ts = laravel::now().timestamp();
    let ts_secs = now_ts.as_second();
    let body = serde_json::to_string(&delivery.payload).map_err(laravel::Error::from)?;
    let previous = webhook
        .previous_secret_encrypted
        .read(WEBHOOKS, webhook.id)
        .ok()
        .flatten()
        .filter(|_| webhook.previous_secret_expires_at.is_some_and(|exp| exp > now_ts))
        .map(String::as_str);
    let signature = build_signature_header(secret, previous, ts_secs, &body);

    Ok(WebhookHttpRequest {
        url: webhook.url.clone(),
        body,
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("X-ActaZ-Event".to_string(), delivery.event_name.clone()),
            ("X-ActaZ-Delivery".to_string(), delivery.delivery_id.clone()),
            ("X-ActaZ-Timestamp".to_string(), ts_secs.to_string()),
            ("X-ActaZ-Signature".to_string(), signature),
        ],
    })
}

async fn mark_delivered(firm_id: i64, id: i64, expected_attempts: i32, status_code: i32) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = {DELIVERY_STATUS_DELIVERED}, last_http_status = {status_code},
             last_error = NULL, delivered_at = {now_ts}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND id = {id}
           AND status = {DELIVERY_STATUS_PENDING} AND attempts = {expected_attempts}"
    )
    .update()
    .await?;
    Ok(())
}

async fn mark_failed(
    firm_id: i64,
    id: i64,
    expected_attempts: i32,
    status_code: Option<i32>,
    error: &str,
) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = {DELIVERY_STATUS_FAILED}, last_http_status = {status_code},
             last_error = {error}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND id = {id}
           AND status = {DELIVERY_STATUS_PENDING} AND attempts = {expected_attempts}"
    )
    .update()
    .await?;
    Ok(())
}

async fn defer_rate_limited(firm_id: i64, id: i64, expected_attempts: i32) -> laravel::Result<()> {
    let now = laravel::now();
    let next_ts = now.plus(1.minutes()).timestamp();
    let now_ts = now.timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET attempts = GREATEST(attempts - 1, 0), next_attempt_at = {next_ts}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND id = {id}
           AND status = {DELIVERY_STATUS_PENDING} AND attempts = {expected_attempts}"
    )
    .update()
    .await?;
    Ok(())
}

async fn schedule_retry_or_fail(
    delivery: &OutboundWebhookDelivery,
    status_code: Option<i32>,
    error: &str,
) -> laravel::Result<()> {
    if delivery.attempts >= delivery.max_attempts {
        return mark_failed(delivery.firm_id, delivery.id, delivery.attempts, status_code, error).await;
    }
    let idx = usize::try_from((delivery.attempts - 1).max(0))
        .unwrap_or(0)
        .min(RETRY_BACKOFF_MINUTES.len() - 1);
    let backoff_mins = RETRY_BACKOFF_MINUTES[idx];
    let now = laravel::now();
    let next_ts = now.plus(backoff_mins.minutes()).timestamp();
    let now_ts = now.timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = {DELIVERY_STATUS_PENDING}, last_http_status = {status_code},
             last_error = {error}, next_attempt_at = {next_ts}, updated_at = {now_ts}
         WHERE firm_id = {delivery.firm_id} AND id = {delivery.id}
           AND status = {DELIVERY_STATUS_PENDING} AND attempts = {delivery.attempts}"
    )
    .update()
    .await?;
    Ok(())
}
