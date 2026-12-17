use app::models::{
    AiUsageEvent, Contact, Deadline, DocumentRequirement, Firm, LegalCase, Publication, Task, WhatsappConnection,
    WhatsappMessage, WhatsappThread,
};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, TokenUsage};
use app::services::whatsapp::meta::{MetaWhatsappClient, NoNetworkWhatsappTransport, WhatsappError, WhatsappErrorKind};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, enable_firm_ai, seed_user_with_permission, sign_payload,
    webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn ai_gate_off_and_budget_exhausted_fallback_with_zero_llm_calls(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-fb".to_string(),
        phone_number_id: "pn-fb".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    // 1. AI gate off -> fallback sent, lead created, 0 LLM calls
    let now_secs = laravel::now().timestamp().as_second();
    let body1 = webhook_payload("pn-fb", "wamid.fb1", "5511977770001", "Preciso de ajuda", now_secs);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body1))
        .body(body1)
        .await
        .assert_status(200);
    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    assert!(
        fake_wa.sent.lock().unwrap()[0]
            .body
            .contains("atendimento automático está indisponível")
    );

    let leads = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::source.eq("whatsapp"))
        .get()
        .await?;
    assert_eq!(leads.len(), 1);

    // 2. Enable AI gate, but set monthly budget = 100 and record 100 tokens used -> fallback, 0 LLM calls
    enable_firm_ai(&mut firm, admin.id, Some(100)).await?;
    create!(AiUsageEvent {
        firm_id: firm.id,
        purpose: "outro".to_string(),
        tier: "balanced".to_string(),
        model: Some("fake-balanced".to_string()),
        total_tokens: 100,
    })
    .await?;

    let body2 = webhook_payload("pn-fb", "wamid.fb2", "5511977770002", "Outra dúvida", now_secs + 1);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body2))
        .body(body2)
        .await
        .assert_status(200);
    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 2);

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn known_client_portal_only_and_sealed_case_never_reaches_llm(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([Ok(AgentCompletion {
        content: r#"{"reply":"Seu processo visível está em andamento e há 1 documento pendente.","handover":true,"confidence":"high"}"#.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(20),
            output_tokens: Some(30),
            thought_tokens: None,
            total_tokens: Some(50),
        }),
        request_id: Some("req-known".to_string()),
        continuation: None,
    })]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-kc".to_string(),
        phone_number_id: "pn-kc".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let contact = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Carlos Cliente".to_string(),
        phone: Some("+55 11 96666-5555".to_string()),
    })
    .await?;
    create!(app::models::PortalAccess {
        firm_id: firm.id,
        contact_id: contact.id,
        status: "ativo".to_string(),
        legal_basis: "lgpd_7_v".to_string(),
    })
    .await?;

    // Case 1: portal_enabled = true, unsealed
    let visible_case = create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        title: "Ação Cível Portal Visível".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: true,
        portal_status_summary_encrypted: Some("Aguardando audiência de conciliação.".to_string()),
    })
    .await?;

    create!(Publication {
        firm_id: firm.id,
        source: "djen".to_string(),
        source_id: "pub-wa-vis-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 12, 1),
        raw_text: "Texto técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "abc-wa".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(visible_case.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Intimação publicada no DJEN.".to_string()),
        portal_summary_approved_by_id: Some(admin.id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;

    create!(Deadline {
        firm_id: firm.id,
        legal_case_id: visible_case.id,
        kind: "procedural".to_string(),
        title: "Prazo Portal Visível".to_string(),
        soft_deadline: civil::date(2026, 12, 5),
        fatal_deadline: civil::date(2026, 12, 10),
        portal_visible: true,
    })
    .await?;

    create!(DocumentRequirement {
        firm_id: firm.id,
        legal_case_id: visible_case.id,
        contact_id: contact.id,
        expected_kind: "comprovante_residencia".to_string(),
        label_encrypted: "RG e CPF atualizados".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: true,
    })
    .await?;

    // Case 2: portal_enabled = false (must NOT reach LLM)
    create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        title: "Caso Interno Oculto".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: false,
    })
    .await?;

    // Case 3: is_sealed = true (must NEVER reach LLM)
    let mut sealed_case = create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        title: "Placeholder".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: false,
    })
    .await?;
    sealed_case
        .write_text(
            app::models::legal_case::CaseText {
                title: "SEGREDO_DE_JUSTICA_SECRETO".to_string(),
                case_number: Some("0000000-00.2026.8.26.0100".to_string()),
                subject: Some("Assunto Sigiloso".to_string()),
                opposing_party: None,
                description: Some("Descrição sigilosa".to_string()),
            },
            true,
        )
        .await?;

    let now_secs = laravel::now().timestamp().as_second();
    let body = webhook_payload(
        "pn-kc",
        "wamid.kc1",
        "5511966665555",
        "Como está meu processo?",
        now_secs,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body))
        .body(body)
        .await
        .assert_status(200);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 1);
    let serialized = serde_json::to_string(&reqs[0]).unwrap();
    assert!(serialized.contains("Ação Cível Portal Visível"));
    assert!(serialized.contains("RG e CPF atualizados"));
    assert!(!serialized.contains("Caso Interno Oculto"));
    assert!(!serialized.contains("SEGREDO_DE_JUSTICA_SECRETO"));

    // Handover task created because handover=true
    let tasks = Task::query()
        .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
        .get()
        .await?;
    assert_eq!(tasks.len(), 1);

    // Usage event recorded
    let usage = AiUsageEvent::query()
        .filter(AiUsageEvent::firm_id.eq(firm.id))
        .get()
        .await?;
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].total_tokens, 50);

    Ok(())
}

#[laravel::test]
async fn erasure_export_and_key_rotation(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact {
        firm_id: firm.id,
        contact_type: "lead".to_string(),
        is_company: false,
        status: "new".to_string(),
        source: "whatsapp".to_string(),
        name: "Ana Export".to_string(),
        phone: Some("+55 11 95555-4444".to_string()),
    })
    .await?;

    let thread = create!(WhatsappThread {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        phone_hash: "hash-exp".to_string(),
        phone_encrypted: "+5511955554444".to_string(),
    })
    .await?;

    create!(WhatsappMessage {
        firm_id: firm.id,
        thread_id: thread.id,
        contact_id: Some(contact.id),
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Mensagem LGPD".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;

    // Export
    let exported = retention::export_for_contact(firm.id, contact.id).await?;
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].messages[0].body, "Mensagem LGPD");

    // Key rotation helper runs cleanly
    let rotated = retention::rotate_encrypted_fields().await?;
    assert_eq!(rotated, 0);

    // Erasure
    retention::scrub_for_contact(firm.id, contact.id, true, "[eliminado]").await?;
    let exported_after = retention::export_for_contact(firm.id, contact.id).await?;
    assert!(exported_after.is_empty());

    Ok(())
}

#[tokio::test]
async fn meta_client_fails_closed_in_testing_and_maps_rate_limits() {
    let err = WhatsappError::from_graph_error(429, Some(130429), "Rate limit".to_string());
    assert!(matches!(err.kind, WhatsappErrorKind::RateLimited { code: 130429, .. }));
    assert!(err.is_retryable());
    assert!(err.backoff_seconds(0) >= 5);

    let client = MetaWhatsappClient::new(
        "https://graph.facebook.com/v21.0",
        "pn-1",
        "tok",
        "ver",
        Arc::new(NoNetworkWhatsappTransport),
    );
    assert!(client.verify_webhook_token("ver"));
    assert!(!client.verify_webhook_token("wrong"));
    let send_res = client.send_text("5511999999999", "Olá").await;
    assert!(send_res.is_err());
}
