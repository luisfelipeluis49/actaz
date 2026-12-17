use app::models::{Contact, Firm, LegalCase, WhatsappConnection, WhatsappMessage};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::AgentCompletion;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, enable_firm_ai, seed_user_with_permission, sign_payload,
    webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn revoked_portal_access_and_duplicate_phone_never_expose_cases(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([
        Ok(AgentCompletion {
            content: r#"{"reply":"Não há processos disponíveis no portal.","handover":false,"confidence":"high"}"#
                .to_string(),
            provider: "fake".to_string(),
            model: "fake-balanced-v1".to_string(),
            tool_calls: Vec::new(),
            citations: Vec::new(),
            finish_reason: Some("completed".to_string()),
            usage: None,
            request_id: None,
            continuation: None,
        }),
        Ok(AgentCompletion {
            content: r#"{"reply":"Qual é o seu nome e assunto?","name":null,"subject":null,"urgency":null,"handover":false,"confidence":"high"}"#.to_string(),
            provider: "fake".to_string(),
            model: "fake-balanced-v1".to_string(),
            tool_calls: Vec::new(),
            citations: Vec::new(),
            finish_reason: Some("completed".to_string()),
            usage: None,
            request_id: None,
            continuation: None,
        }),
    ]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-rev".to_string(),
        phone_number_id: "pn-rev".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    // 1. Revoked portal access -> load_portal_visible_cases_for_contact returns empty.
    let revoked_client = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente Revogado".to_string(),
        phone: Some("+55 11 91111-2222".to_string()),
    })
    .await?;
    create!(app::models::PortalAccess {
        firm_id: firm.id,
        contact_id: revoked_client.id,
        status: "revogado".to_string(),
        legal_basis: "lgpd_7_v".to_string(),
    })
    .await?;
    create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(revoked_client.id),
        title: "Processo Revogado Secreto".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: true,
        portal_status_summary_encrypted: Some("Resumo confidencial".to_string()),
    })
    .await?;

    let now_secs = laravel::now().timestamp().as_second();
    let body_rev = webhook_payload(
        "pn-rev",
        "wamid.rev1",
        "5511911112222",
        "Como está meu processo?",
        now_secs,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body_rev))
        .body(body_rev)
        .await
        .assert_status(200);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 1);
    let sys_prompt = serde_json::to_string(&reqs[0].turns).unwrap();
    assert!(!sys_prompt.contains("Processo Revogado Secreto"));
    assert!(!sys_prompt.contains("Resumo confidencial"));

    // 2. Two contacts sharing a phone -> treated as unknown (intake flow, no case data) + flagged potential_duplicate.
    let dup_a = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Duplicado A".to_string(),
        phone: Some("+55 11 92222-3333".to_string()),
    })
    .await?;
    let _dup_b = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Duplicado B".to_string(),
        phone: Some("+55 11 92222-3333".to_string()),
    })
    .await?;
    create!(app::models::PortalAccess {
        firm_id: firm.id,
        contact_id: dup_a.id,
        status: "ativo".to_string(),
        legal_basis: "lgpd_7_v".to_string(),
    })
    .await?;
    create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(dup_a.id),
        title: "Caso Duplicado Privado".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: true,
        portal_status_summary_encrypted: Some("Não pode vazar".to_string()),
    })
    .await?;

    // 1st message: privacy notice (0 LLM calls). 2nd message: intake LLM call, no case data, flagged potential_duplicate.
    let dup1 = webhook_payload("pn-rev", "wamid.dup1", "5511922223333", "Oi", now_secs + 1);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &dup1))
        .body(dup1)
        .await
        .assert_status(200);
    let dup2 = webhook_payload(
        "pn-rev",
        "wamid.dup2",
        "5511922223333",
        "Quero falar sobre meu caso",
        now_secs + 2,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &dup2))
        .body(dup2)
        .await
        .assert_status(200);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 2);
    let intake_prompt = serde_json::to_string(&reqs[1].turns).unwrap();
    assert!(!intake_prompt.contains("Caso Duplicado Privado"));
    assert!(!intake_prompt.contains("Não pode vazar"));

    let dup_entries = app::models::ChannelCaptureEntry::query()
        .filter(
            app::models::ChannelCaptureEntry::firm_id.eq(firm.id)
                & app::models::ChannelCaptureEntry::potential_duplicate.eq(true),
        )
        .get()
        .await?;
    assert!(!dup_entries.is_empty());

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn over_cap_31st_message_does_not_error_and_known_client_bypasses_cap(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(Arc::new(ScriptedProvider::new([])))));

    let firm = create!(Firm::factory() {}).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-cap".to_string(),
        phone_number_id: "pn-cap".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    // Seed hourly cap at 30 for unknown number +5511933334444.
    let now = laravel::now();
    let bucket_epoch = now.timestamp().as_second() - now.timestamp().as_second().rem_euclid(3600);
    let bucket_start = laravel::time::Timestamp::from_second(bucket_epoch).unwrap();
    let unknown_phone = "+5511933334444";
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    hasher.update(format!("{}:phone:{unknown_phone}", firm.id).as_bytes());
    let cap_key = format!("sender:{}", hex::encode(hasher.finalize()));
    laravel::db::query!(
        "INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
         VALUES ({firm.id}, 'whatsapp', {cap_key}, {bucket_start}, 30)"
    )
    .insert()
    .await?;

    let now_secs = now.timestamp().as_second();
    let body31 = webhook_payload("pn-cap", "wamid.cap31", "5511933334444", "Mensagem 31", now_secs);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body31))
        .body(body31)
        .await
        .assert_status(200);

    // Inbound message stored encrypted on thread without a contact_id (no FK crash).
    let msg = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm.id) & WhatsappMessage::wamid.eq(Some("wamid.cap31".to_string())))
        .first_or_fail()
        .await?;
    assert_eq!(msg.contact_id, None);
    assert_eq!(msg.body_encrypted.as_str(), "Mensagem 31");

    // Known client bypasses the 30/hr new-contact cap even when their phone bucket is at 30.
    let known = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente Frequente".to_string(),
        phone: Some("+55 11 93333-5555".to_string()),
    })
    .await?;
    let known_phone = "+5511933335555";
    let mut kh = sha2::Sha256::new();
    kh.update(format!("{}:phone:{known_phone}", firm.id).as_bytes());
    let known_cap_key = format!("sender:{}", hex::encode(kh.finalize()));
    laravel::db::query!(
        "INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
         VALUES ({firm.id}, 'whatsapp', {known_cap_key}, {bucket_start}, 30)"
    )
    .insert()
    .await?;

    let body_known = webhook_payload("pn-cap", "wamid.knowncap", "5511933335555", "Olá equipe", now_secs + 1);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body_known))
        .body(body_known)
        .await
        .assert_status(200);

    let known_entry = app::models::ChannelCaptureEntry::query()
        .filter(
            app::models::ChannelCaptureEntry::firm_id.eq(firm.id)
                & app::models::ChannelCaptureEntry::contact_id.eq(known.id),
        )
        .first()
        .await?;
    assert!(known_entry.is_some());

    Ok(())
}
