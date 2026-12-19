//! PII redaction gate on the WhatsApp assistant (#213, ADR 0075): the inbound text reaches the provider as
//! placeholders and the JSON reply that comes back is restored before it is sent to the client.

use std::sync::Arc;

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{Contact, Firm, User, WhatsappConnection};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::LlmProvider;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use hmac::{Hmac, KeyInit, Mac};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::Sha256;

use crate::common::pii_support;
use pii_support::{CPF, Capture, completion, sentence};

const SECRET: &str = "meta-app-secret-123";

fn app_with_whatsapp_and_gemini() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", SECRET)
        .with_env("GEMINI_API_KEY", "synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn text_message_value(from: &str, body: &str, ts: i64) -> serde_json::Value {
    json!({
        "messaging_product": "whatsapp",
        "metadata": {"display_phone_number": "+5511999990000", "phone_number_id": "pn-pii"},
        "contacts": [{"profile": {"name": "Maria Silva"}, "wa_id": from}],
        "messages": [{"from": from, "id": "wamid.pii1", "timestamp": ts.to_string(), "type": "text", "text": {"body": body}}]
    })
}

fn signed_payload(from: &str, body: &str, ts: i64) -> (Vec<u8>, String) {
    let change = json!({"field": "messages", "value": text_message_value(from, body, ts)});
    let payload = serde_json::to_vec(&json!({
        "object": "whatsapp_business_account",
        "entry": [{"id": "waba-1", "changes": [change]}]
    }))
    .unwrap();
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(SECRET.as_bytes()).unwrap();
    mac.update(&payload);
    let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    (payload, signature)
}

async fn firm_with_ai(admin: &User) -> laravel::Result<Firm> {
    let mut firm = create!(Firm::factory() {}).await?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.revocation_phone = Some("+55 11 3333-4444".to_string());
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.transfer_basis_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;
    Ok(firm)
}

async fn connect_whatsapp(firm: &Firm) -> laravel::Result<WhatsappConnection> {
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-pii".to_string(),
        phone_number_id: "pn-pii".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await
}

async fn seed_client_firm() -> laravel::Result<Firm> {
    let admin = create!(User::factory() {}).await?;
    let firm = firm_with_ai(&admin).await?;
    connect_whatsapp(&firm).await?;
    create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente PII".to_string(),
        phone: Some("+55 11 94444-6666".to_string()),
    })
    .await?;
    Ok(firm)
}

async fn post_inbound(app: &Application, text: &str) {
    let (payload, signature) = signed_payload("5511944446666", text, laravel::now().timestamp().as_second());
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", signature)
        .body(payload)
        .await
        .assert_status(200);
}

/// Sends one inbound message that carries every identifier; the model replies with a CPF placeholder.
async fn inbound_exchange(app: &Application) -> laravel::Result<(Arc<Capture>, Arc<FakeWhatsappClient>)> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let reply = r#"{"reply":"Anotei o CPF [CPF_1], obrigado.","handover":false,"confidence":"high"}"#;
    let capture = Arc::new(Capture::scripted([completion(reply)]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(Arc::clone(&capture) as Arc<dyn LlmProvider>)));
    seed_client_firm().await?;
    post_inbound(app, &sentence()).await;
    Ok((capture, fake_wa))
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn inbound_text_reaches_the_provider_as_placeholders(app: Application) -> laravel::Result<()> {
    let (capture, _) = inbound_exchange(&app).await?;
    assert_eq!(capture.requests().len(), 1);
    capture.assert_clean();
    assert!(capture.everything_sent().contains("[CPF_1]"));
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn the_json_reply_is_restored_before_it_is_sent(app: Application) -> laravel::Result<()> {
    let (_, fake_wa) = inbound_exchange(&app).await?;
    let sent = fake_wa.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    let expected = format!("Anotei o CPF {CPF}, obrigado.");
    assert!(sent[0].body.contains(&expected), "{}", sent[0].body);
    Ok(())
}
