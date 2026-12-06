use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::jobs::ProcessWhatsappWebhook;
use crate::services::whatsapp::webhook;

fn query_param(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return v.replace('+', " ");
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
