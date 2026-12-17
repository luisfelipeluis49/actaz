use app::models::{Contact, Firm, Task, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, TokenUsage};
use app::services::whatsapp::meta::push_capped_chunk;
use app::services::whatsapp::webhook::{
    MAX_WEBHOOK_ATTEMPTS, claim_event_by_id, normalize_whatsapp_phone, phone_hash_for_firm, process_pending_for_firm,
};
use app::services::whatsapp::{
    BoxFuture as WaBoxFuture, DownloadedWhatsappMedia, FakeWhatsappClient, WhatsappClient, WhatsappClientOverride,
    retention,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp, app_with_whatsapp_and_gemini, enable_firm_ai, seed_user_with_permission,
    sign_payload, webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn unknown_sender_intake_creates_lead_and_handover_task(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([Ok(AgentCompletion {
        content: r#"{"reply":"Obrigado, João! Encaminhei seu caso trabalhista urgente para nossa equipe.","name":"João Souza","subject":"Rescisão trabalhista","urgency":"alta","handover":true,"confidence":"high"}"#.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(15),
            output_tokens: Some(25),
            thought_tokens: None,
            total_tokens: Some(40),
        }),
        request_id: Some("req-intake".to_string()),
        continuation: None,
    })]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-in".to_string(),
        phone_number_id: "pn-in".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let now_secs = laravel::now().timestamp().as_second();
    // 1st message receives the deterministic privacy notice with 0 LLM calls.
    let notice_body = webhook_payload(
        "pn-in",
        "wamid.in0",
        "5511944443333",
        "Olá, preciso de atendimento",
        now_secs,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &notice_body))
        .body(notice_body)
        .await
        .assert_status(200);
    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);

    // 2nd message acknowledges privacy and runs the AI intake exchange.
    let body = webhook_payload(
        "pn-in",
        "wamid.in1",
        "5511944443333",
        "Sou João Souza, fui demitido sem justa causa hoje e preciso falar com um advogado urgente",
        now_secs + 1,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body))
        .body(body)
        .await
        .assert_status(200);

    let leads = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::source.eq("whatsapp"))
        .get()
        .await?;
    assert_eq!(leads.len(), 1);
    assert_eq!(leads[0].name, "João Souza");
    assert_eq!(
        leads[0].subject.as_deref().map(String::as_str),
        Some("Rescisão trabalhista")
    );

    let tasks = Task::query()
        .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
        .get()
        .await?;
    assert_eq!(tasks.len(), 1);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 2);

    // Inbound messages stored before/during lead creation must have contact_id backfilled
    let msgs = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm.id) & WhatsappMessage::direction.eq("inbound"))
        .get()
        .await?;
    assert_eq!(msgs.len(), 2);
    assert!(msgs.iter().all(|m| m.contact_id == Some(leads[0].id)));

    Ok(())
}

struct FailingWhatsappClient;

impl WhatsappClient for FailingWhatsappClient {
    fn send_text<'a>(&'a self, _to_phone: &'a str, _body: &'a str) -> WaBoxFuture<'a, laravel::Result<String>> {
        Box::pin(async { Err(laravel::abort_with(502, "simulated 502")) })
    }

    fn send_template<'a>(
        &'a self,
        _to_phone: &'a str,
        _template_name: &'a str,
        _language_code: &'a str,
        _body_params: &'a [String],
    ) -> WaBoxFuture<'a, laravel::Result<String>> {
        Box::pin(async { Err(laravel::abort_with(502, "simulated 502")) })
    }

    fn download_media<'a>(&'a self, _media_id: &'a str) -> WaBoxFuture<'a, laravel::Result<DownloadedWhatsappMedia>> {
        Box::pin(async { Err(laravel::abort_with(502, "simulated 502")) })
    }

    fn verify_webhook_token(&self, _token: &str) -> bool {
        false
    }
}

#[laravel::test(app = app_with_whatsapp)]
async fn webhook_atomic_claim_and_retry_on_send_failure(app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-r".to_string(),
        phone_number_id: "pn-r".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "ver".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let ev = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.retry.1".to_string(),
        phone_number_id: "pn-r".to_string(),
        phone_hash: Some(phone_hash_for_firm(firm.id, &normalize_whatsapp_phone("5511933332222"))),
        payload_encrypted: json!({
            "wamid": "wamid.retry.1",
            "from": "5511933332222",
            "timestamp": laravel::now().timestamp().as_second(),
            "message_type": "text",
            "body": "Teste de falha",
            "profile_name": "Pedro"
        })
        .to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "queued".to_string(),
        attempts: 0,
    })
    .await?;

    // Atomic claim: first succeeds, second is refused
    let claimed_1 = claim_event_by_id(firm.id, ev.id).await?;
    assert!(claimed_1.is_some());
    let claimed_2 = claim_event_by_id(firm.id, ev.id).await?;
    assert!(claimed_2.is_none());

    // Reset to queued and run process_pending_for_firm with FailingWhatsappClient
    laravel::db::query!("UPDATE whatsapp_webhook_events SET status = 'queued', attempts = 0 WHERE id = {ev.id}")
        .update()
        .await?;

    let failing_client: Arc<dyn WhatsappClient> = Arc::new(FailingWhatsappClient);
    let gemini = app.config().section::<app::config::services::Gemini>();

    // Attempt 1..MAX_WEBHOOK_ATTEMPTS-1 -> stays 'queued' so retries work
    for attempt in 1..MAX_WEBHOOK_ATTEMPTS {
        let res = process_pending_for_firm(firm.id, &failing_client, gemini, None).await;
        assert!(res.is_err());
        let row = WhatsappWebhookEvent::find_or_fail(ev.id).await?;
        assert_eq!(row.status, "queued");
        assert_eq!(row.attempts, attempt);
    }

    // Final attempt -> marked 'failed'
    let res_final = process_pending_for_firm(firm.id, &failing_client, gemini, None).await;
    assert!(res_final.is_err());
    let row_final = WhatsappWebhookEvent::find_or_fail(ev.id).await?;
    assert_eq!(row_final.status, "failed");
    assert_eq!(row_final.attempts, MAX_WEBHOOK_ATTEMPTS);

    Ok(())
}

#[laravel::test]
async fn anonymization_and_erasure_cover_webhook_events_and_null_contact_messages(
    _: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "whatsapp".to_string(),
        name: "Cliente Anon".to_string(),
        phone: Some("+55 11 92222-1111".to_string()),
    })
    .await?;
    let phone_hash = phone_hash_for_firm(firm.id, &normalize_whatsapp_phone("5511922221111"));

    let thread = create!(WhatsappThread {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        phone_hash: phone_hash.clone(),
        phone_encrypted: "+5511922221111".to_string(),
    })
    .await?;

    // Message stored with contact_id = None (e.g., before lead link)
    let msg = create!(WhatsappMessage {
        firm_id: firm.id,
        thread_id: thread.id,
        contact_id: None,
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Dado sensível pré-vínculo".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;

    let ev = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.anon.1".to_string(),
        phone_number_id: "pn-anon".to_string(),
        phone_hash: Some(phone_hash.clone()),
        payload_encrypted: r#"{"from":"5511922221111","body":"Dado sensível"}"#.to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;

    // Anonymize (erase_completely = false)
    retention::scrub_for_contact(firm.id, contact.id, false, "[eliminado]").await?;
    let msg_after = WhatsappMessage::find_or_fail(msg.id).await?;
    assert_eq!(msg_after.body_encrypted.as_str(), "[eliminado]");
    let ev_after = WhatsappWebhookEvent::find_or_fail(ev.id).await?;
    assert!(!ev_after.payload_encrypted.as_str().contains("Dado sensível"));

    // Full erasure (erase_completely = true) removes thread, message, and webhook event
    let contact2 = create!(Contact {
        firm_id: firm.id,
        contact_type: "lead".to_string(),
        is_company: false,
        status: "new".to_string(),
        source: "whatsapp".to_string(),
        name: "Cliente Erase".to_string(),
        phone: Some("+55 11 92222-3333".to_string()),
    })
    .await?;
    let phone_hash2 = phone_hash_for_firm(firm.id, &normalize_whatsapp_phone("5511922223333"));
    let thread2 = create!(WhatsappThread {
        firm_id: firm.id,
        contact_id: Some(contact2.id),
        phone_hash: phone_hash2.clone(),
        phone_encrypted: "+5511922223333".to_string(),
    })
    .await?;
    let msg2 = create!(WhatsappMessage {
        firm_id: firm.id,
        thread_id: thread2.id,
        contact_id: None,
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Dado para apagar".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;
    let ev2 = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.erase.2".to_string(),
        phone_number_id: "pn-anon".to_string(),
        phone_hash: Some(phone_hash2),
        payload_encrypted: "x".to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;
    retention::scrub_for_contact(firm.id, contact2.id, true, "[eliminado]").await?;
    assert!(WhatsappMessage::find(msg2.id).await?.is_none());
    assert!(WhatsappThread::find(thread2.id).await?.is_none());
    assert!(WhatsappWebhookEvent::find(ev2.id).await?.is_none());

    Ok(())
}

#[test]
fn capped_media_reader_aborts_past_limit() {
    let mut buf = Vec::new();
    assert!(push_capped_chunk(&mut buf, b"hello", 10, 200).is_ok());
    assert!(push_capped_chunk(&mut buf, b"world", 10, 200).is_ok());
    assert_eq!(buf, b"helloworld");
    assert!(push_capped_chunk(&mut buf, b"!", 10, 200).is_err());
}
