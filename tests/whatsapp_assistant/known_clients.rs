use app::models::{
    AiUsageEvent, Contact, Deadline, DocumentRequirement, Firm, Publication, WhatsappMessage, WhatsappThread,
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
    ScriptedProvider, app_with_whatsapp_and_gemini, completion, connect_whatsapp, crm_task_count, deliver_webhook,
    enable_firm_ai, seed_case, seed_client, seed_portal_access, seed_user_with_permission, webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn ai_gate_off_and_budget_exhausted_fallback_with_zero_llm_calls(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", None).await?;
    connect_whatsapp(firm.id, "waba-fb", "pn-fb", "tok", "verify-secret").await?;

    // 1. AI gate off -> fallback sent, lead created, 0 LLM calls
    let now_secs = laravel::now().timestamp().as_second();
    let body1 = webhook_payload("pn-fb", "wamid.fb1", "5511977770001", "Preciso de ajuda", now_secs);
    deliver_webhook(&app, body1).await;
    assert_gate_off_fallback_created_one_lead(&scripted, &fake_wa, firm.id).await?;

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
    deliver_webhook(&app, body2).await;
    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 2);

    Ok(())
}

async fn assert_gate_off_fallback_created_one_lead(
    scripted: &ScriptedProvider,
    fake_wa: &FakeWhatsappClient,
    firm_id: i64,
) -> laravel::Result<()> {
    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    assert!(
        fake_wa.sent.lock().unwrap()[0]
            .body
            .contains("Uma pessoa da nossa equipe vai responder")
    );

    let leads = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::source.eq("whatsapp"))
        .get()
        .await?;
    assert_eq!(leads.len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn known_client_portal_only_and_sealed_case_never_reaches_llm(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([Ok(known_client_completion())]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    connect_whatsapp(firm.id, "waba-kc", "pn-kc", "tok", "verify-secret").await?;

    seed_portal_client_with_cases(firm.id, admin.id).await?;

    let now_secs = laravel::now().timestamp().as_second();
    let body = webhook_payload(
        "pn-kc",
        "wamid.kc1",
        "5511966665555",
        "Como está meu processo?",
        now_secs,
    );
    deliver_webhook(&app, body).await;

    assert_llm_saw_only_the_visible_case(&scripted);

    // Handover task created because handover=true
    assert_eq!(crm_task_count(firm.id).await?, 1);

    // Usage event recorded
    let usage = AiUsageEvent::query()
        .filter(AiUsageEvent::firm_id.eq(firm.id))
        .get()
        .await?;
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].total_tokens, 50);

    Ok(())
}

fn assert_llm_saw_only_the_visible_case(scripted: &ScriptedProvider) {
    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 1);
    let serialized = serde_json::to_string(&reqs[0]).unwrap();
    assert!(serialized.contains("Ação Cível Portal Visível"));
    assert!(serialized.contains("RG e CPF atualizados"));
    assert!(!serialized.contains("Caso Interno Oculto"));
    assert!(!serialized.contains("SEGREDO_DE_JUSTICA_SECRETO"));
}

fn known_client_completion() -> AgentCompletion {
    AgentCompletion {
        usage: Some(TokenUsage {
            input_tokens: Some(20),
            output_tokens: Some(30),
            thought_tokens: None,
            total_tokens: Some(50),
        }),
        request_id: Some("req-known".to_string()),
        ..completion(
            r#"{"reply":"Seu processo visível está em andamento e há 1 documento pendente.","handover":true,"confidence":"high"}"#,
        )
    }
}

async fn seed_portal_client_with_cases(firm_id: i64, approver_id: i64) -> laravel::Result<()> {
    let contact = seed_client(firm_id, "Carlos Cliente", "+55 11 96666-5555").await?;
    seed_portal_access(firm_id, contact.id, "ativo").await?;
    seed_visible_case_material(firm_id, contact.id, approver_id).await?;
    seed_hidden_cases(firm_id, contact.id).await
}

/// Case 1: portal_enabled = true and unsealed, with a publication, a deadline and a document requirement.
async fn seed_visible_case_material(firm_id: i64, contact_id: i64, approver_id: i64) -> laravel::Result<()> {
    let visible_case = seed_case(
        firm_id,
        contact_id,
        "Ação Cível Portal Visível",
        Some("Aguardando audiência de conciliação."),
    )
    .await?;
    seed_portal_publication(firm_id, visible_case.id, approver_id).await?;

    create!(Deadline {
        firm_id: firm_id,
        legal_case_id: visible_case.id,
        kind: "procedural".to_string(),
        title: "Prazo Portal Visível".to_string(),
        soft_deadline: civil::date(2026, 12, 5),
        fatal_deadline: civil::date(2026, 12, 10),
        portal_visible: true,
    })
    .await?;

    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: visible_case.id,
        contact_id: contact_id,
        expected_kind: "comprovante_residencia".to_string(),
        label_encrypted: "RG e CPF atualizados".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: true,
    })
    .await?;
    Ok(())
}

async fn seed_portal_publication(firm_id: i64, case_id: i64, approver_id: i64) -> laravel::Result<()> {
    create!(Publication {
        firm_id: firm_id,
        source: "djen".to_string(),
        source_id: "pub-wa-vis-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 12, 1),
        raw_text: "Texto técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "abc-wa".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Intimação publicada no DJEN.".to_string()),
        portal_summary_approved_by_id: Some(approver_id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

/// Case 2 is not portal enabled and case 3 is sealed: neither may reach the LLM.
async fn seed_hidden_cases(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    seed_case(firm_id, contact_id, "Caso Interno Oculto", None).await?;

    let mut sealed_case = seed_case(firm_id, contact_id, "Placeholder", None).await?;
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
    seed_contact_message(firm.id, contact.id).await?;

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

async fn seed_contact_message(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let phone = app::services::whatsapp::webhook::normalize_whatsapp_phone("+5511955554444");
    let phone_hash = app::services::whatsapp::webhook::phone_hash_for_firm(firm_id, &phone)?;
    let thread = create!(WhatsappThread {
        firm_id: firm_id,
        contact_id: Some(contact_id),
        phone_hash: phone_hash,
        phone_encrypted: phone,
    })
    .await?;

    create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: Some(contact_id),
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Mensagem LGPD".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn meta_client_fails_closed_in_testing_and_maps_rate_limits() {
    let err = WhatsappError::from_graph_error(429, Some(130429), "Rate limit".to_string());
    assert!(matches!(err.kind, WhatsappErrorKind::RateLimited { code: 130429, .. }));
    assert!(err.is_retryable());
    assert!(err.backoff_seconds(0) >= 5);

    let client = MetaWhatsappClient::new(
        "https://graph.facebook.com/v25.0",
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

/// Meta may name an account without the ninth digit (#519): the contact is found, and the answer goes to that number.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn the_answer_goes_to_the_number_as_meta_sent_it(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    let firm = create!(Firm::factory() {}).await?;
    seed_user_with_permission(firm.id, "Administrator", None).await?;
    connect_whatsapp(firm.id, "waba-nine", "pn-nine", "tok", "verify-secret").await?;
    let phone = Some("(31) 97777-0011".to_string());
    let maria = create!(Contact::factory() { firm_id: firm.id, phone: phone }).await?;

    let now = laravel::now().timestamp().as_second();
    let body = webhook_payload("pn-nine", "wamid.nine1", "553177770011", "Preciso de ajuda", now);
    deliver_webhook(&app, body).await;

    let sent: Vec<_> = fake_wa
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|m| m.to_phone.trim_start_matches('+').to_owned())
        .collect();
    assert_eq!(sent, ["553177770011"]);
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm.id))
        .pluck(Contact::id)
        .await?;
    assert_eq!(contacts, [maria.id]);
    Ok(())
}
