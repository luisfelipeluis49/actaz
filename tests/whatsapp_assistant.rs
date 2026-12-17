use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    AiUsageEvent, Contact, Deadline, DocumentRequirement, Firm, FirmUser, LegalCase, Permission, Profile,
    ProfilePermission, Publication, Task, User, WhatsappConnection, WhatsappMessage, WhatsappThread,
    WhatsappWebhookEvent,
};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
    TokenUsage,
};
use app::services::whatsapp::meta::{
    MetaWhatsappClient, NoNetworkWhatsappTransport, WhatsappError, WhatsappErrorKind, push_capped_chunk,
};
use app::services::whatsapp::webhook::{
    MAX_WEBHOOK_ATTEMPTS, claim_event_by_id, normalize_whatsapp_phone, phone_hash_for_firm, process_pending_for_firm,
};
use app::services::whatsapp::{
    BoxFuture as WaBoxFuture, DownloadedWhatsappMedia, FakeWhatsappClient, WhatsappClient, WhatsappClientOverride,
    retention,
};
use hmac::{Hmac, KeyInit, Mac};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::json;
use sha2::Sha256;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move {
            next.unwrap_or_else(|| {
                Ok(AgentCompletion {
                    content: r#"{"reply":"Resposta padrão","handover":false,"confidence":"high"}"#.to_string(),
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
                    request_id: Some("req-wa-1".to_string()),
                    continuation: None,
                })
            })
        })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

fn sign_payload(secret: &str, body: &[u8]) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

fn webhook_payload(phone_number_id: &str, wamid: &str, from: &str, body: &str, ts: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "waba-1",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": {
                        "display_phone_number": "+5511999990000",
                        "phone_number_id": phone_number_id
                    },
                    "contacts": [{
                        "profile": { "name": "Maria Silva" },
                        "wa_id": from
                    }],
                    "messages": [{
                        "from": from,
                        "id": wamid,
                        "timestamp": ts.to_string(),
                        "type": "text",
                        "text": { "body": body }
                    }]
                }
            }]
        }]
    }))
    .unwrap()
}

async fn enable_firm_ai(firm: &mut Firm, user_id: i64, budget: Option<u64>) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.revocation_phone = Some("+55 11 3333-4444".to_string());
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.transfer_basis_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(user_id);
    identity.ai_monthly_token_budget = budget;
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;
    Ok(())
}

async fn seed_user_with_permission(firm_id: i64, profile_name: &str, perm_key: Option<&str>) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    let profile = match Profile::query().filter(Profile::name.eq(profile_name)).first().await? {
        Some(p) => p,
        None => {
            create!(Profile {
                name: profile_name.to_string(),
                label_pt: profile_name.to_string(),
                description: format!("Perfil {profile_name}"),
            })
            .await?
        }
    };
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    if let Some(key) = perm_key {
        let perm = match Permission::query().filter(Permission::key.eq(key)).first().await? {
            Some(p) => p,
            None => {
                create!(Permission {
                    key: key.to_string(),
                    area: "crm".to_string(),
                    description: "Test permission".to_string(),
                })
                .await?
            }
        };
        let exists = ProfilePermission::query()
            .filter(ProfilePermission::profile_id.eq(profile.id) & ProfilePermission::permission_id.eq(perm.id))
            .first()
            .await?;
        if exists.is_none() {
            create!(ProfilePermission {
                profile_id: profile.id,
                permission_id: perm.id,
            })
            .await?;
        }
    }
    Ok(user)
}

fn app_with_whatsapp() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", "meta-app-secret-123")
        .create()
}

fn app_with_whatsapp_and_gemini() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", "meta-app-secret-123")
        .with_env("GEMINI_API_KEY", "synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

#[laravel::test(app = app_with_whatsapp)]
async fn webhook_challenge_signature_replay_and_unknown_number(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret-abc"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));

    let firm = create!(Firm::factory() {}).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-1".to_string(),
        phone_number_id: "pn-100".to_string(),
        display_phone_number: Some("+55 11 99999-0000".to_string()),
        access_token_encrypted: "sys-token-secret".to_string(),
        verify_token_encrypted: "verify-secret-abc".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    // 1. Challenge verify: valid (including %XX percent-decoding) vs invalid
    let ok_res = app
        .get("/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token=verify%2Dsecret%2Dabc&hub.challenge=chal%20999")
        .await;
    ok_res.assert_status(200);
    assert_eq!(ok_res.text(), "chal 999");

    app.get("/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token=wrong&hub.challenge=chal-999")
        .await
        .assert_status(403);

    // 2. Missing / invalid signature -> 401
    let body = webhook_payload(
        "pn-100",
        "wamid.1",
        "5511988887777",
        "Olá",
        laravel::now().timestamp().as_second(),
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .body(body.clone())
        .await
        .assert_status(401);

    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", "sha256=0000")
        .body(body.clone())
        .await
        .assert_status(401);

    // 3. Valid signature -> 200 and processed
    let sig = sign_payload("meta-app-secret-123", &body);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sig.clone())
        .body(body.clone())
        .await
        .assert_status(200);

    // 4. Idempotent replay (same wamid) -> still 200, only 1 event & 1 inbound message
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sig)
        .body(body)
        .await
        .assert_status(200);

    let events = WhatsappWebhookEvent::query()
        .filter(WhatsappWebhookEvent::firm_id.eq(firm.id))
        .get()
        .await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].status, "processed");

    let inbound_msgs = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm.id) & WhatsappMessage::direction.eq("inbound"))
        .get()
        .await?;
    assert_eq!(inbound_msgs.len(), 1);

    // 5. Unknown phone_number_id -> 200, 0 events
    let unknown_body = webhook_payload(
        "pn-unknown",
        "wamid.unknown",
        "5511977776666",
        "Oi",
        laravel::now().timestamp().as_second(),
    );
    let unknown_sig = sign_payload("meta-app-secret-123", &unknown_body);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", unknown_sig)
        .body(unknown_body)
        .await
        .assert_status(200);

    let unknown_events = WhatsappWebhookEvent::query()
        .filter(WhatsappWebhookEvent::wamid.eq("wamid.unknown"))
        .get()
        .await?;
    assert!(unknown_events.is_empty());

    Ok(())
}

#[laravel::test]
async fn adm_settings_policy_and_cross_firm_isolation(app: Application) -> laravel::Result<()> {
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;

    let admin_a = seed_user_with_permission(firm_a.id, "Administrator", Some("whatsapp.gerir")).await?;
    let collab_a = seed_user_with_permission(firm_a.id, "Collaborator", None).await?;

    // Unpermitted user -> 403
    app.get("/erp/crm/whatsapp")
        .acting_as(&collab_a)
        .await
        .assert_status(403);

    app.get("/adm/whatsapp").acting_as(&collab_a).await.assert_status(403);

    // Admin A cannot save firm B -> 404
    app.post(format!("/adm/whatsapp/{}", firm_b.id))
        .acting_as(&admin_a)
        .json(json!({
            "waba_id": "waba-b",
            "phone_number_id": "pn-b",
            "access_token": "tok",
            "verify_token": "ver",
        }))
        .await
        .assert_status(404);

    // Admin A saves firm A connection -> token never returned
    app.post(format!("/adm/whatsapp/{}", firm_a.id))
        .acting_as(&admin_a)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
            "display_phone_number": "+55 11 91111-2222",
            "access_token": "super-secret-sys-token",
            "verify_token": "super-secret-verify",
        }))
        .await
        .assert_redirect();

    let page_res = app.get("/adm/whatsapp").acting_as(&admin_a).await;
    page_res.assert_status(200);
    let body_text = page_res.text();
    assert!(!body_text.contains("super-secret-sys-token"));
    assert!(!body_text.contains("super-secret-verify"));

    // Updating existing connection without expected_revision -> 422
    app.post(format!("/adm/whatsapp/{}", firm_a.id))
        .acting_as(&admin_a)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
        }))
        .await
        .assert_status(422);

    // Updating existing connection with stale expected_revision -> 422
    app.post(format!("/adm/whatsapp/{}", firm_a.id))
        .acting_as(&admin_a)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
            "expected_revision": 99,
        }))
        .await
        .assert_status(422);

    // Cross-firm thread access -> 404
    let thread_b = create!(WhatsappThread {
        firm_id: firm_b.id,
        phone_hash: "hash-b".to_string(),
        phone_encrypted: "5511900000001".to_string(),
    })
    .await?;
    app.get(format!("/erp/crm/whatsapp/{}", thread_b.id))
        .acting_as(&admin_a)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn window_template_and_opt_out_rules(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));

    let firm = create!(Firm::factory() {}).await?;
    let staff = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-w".to_string(),
        phone_number_id: "pn-w".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let now_secs = laravel::now().timestamp().as_second();
    let past_exp = Timestamp::from_second(now_secs - 3600).unwrap();
    let future_exp = Timestamp::from_second(now_secs + 3600).unwrap();

    // Thread with expired window and no opt-in
    let normalized_win_phone = normalize_whatsapp_phone("5511988881111");
    let mut thread = create!(WhatsappThread {
        firm_id: firm.id,
        phone_hash: phone_hash_for_firm(firm.id, &normalized_win_phone),
        phone_encrypted: normalized_win_phone,
        window_expires_at: Some(past_exp),
    })
    .await?;

    // Free-form reply outside 24h window -> 422
    app.post(format!("/erp/crm/whatsapp/{}/reply", thread.id))
        .acting_as(&staff)
        .json(json!({ "body": "Tentativa fora da janela" }))
        .await
        .assert_status(422);

    // Template without opt-in -> Err
    let client_dyn: Arc<dyn WhatsappClient> = fake_wa.clone();
    let tpl_no_optin = retention::send_template_message(
        firm.id,
        thread.id,
        Some(staff.id),
        "aviso_consulta",
        "pt_BR",
        &[],
        &client_dyn,
    )
    .await;
    assert!(tpl_no_optin.is_err());

    // Record opt-in and open 24h window
    let now_ts = laravel::now().timestamp();
    update!(thread {
        opted_in_at: Some(now_ts),
        window_expires_at: Some(future_exp),
    })
    .await?;

    // Non-pt_BR template -> Err
    let tpl_en = retention::send_template_message(
        firm.id,
        thread.id,
        Some(staff.id),
        "aviso_consulta",
        "en_US",
        &[],
        &client_dyn,
    )
    .await;
    assert!(tpl_en.is_err());

    // Valid pt_BR template -> succeeds
    let tpl_ok = retention::send_template_message(
        firm.id,
        thread.id,
        Some(staff.id),
        "aviso_consulta",
        "pt_BR",
        &["10/12/2026".to_string()],
        &client_dyn,
    )
    .await?;
    assert_eq!(tpl_ok.message_type, "template");
    assert_eq!(fake_wa.sent_templates.lock().unwrap().len(), 1);

    // Valid manual reply inside 24h window -> succeeds
    app.post(format!("/erp/crm/whatsapp/{}/reply", thread.id))
        .acting_as(&staff)
        .json(json!({ "body": "Olá, já vamos te atender." }))
        .await
        .assert_redirect();
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);

    let optout_at = laravel::now().timestamp().as_second() + 1; // opt-out "SAIR", after the opt-in
    let optout_body = webhook_payload("pn-w", "wamid.sair", "5511988881111", "SAIR", optout_at);
    let sig = sign_payload("meta-app-secret-123", &optout_body);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sig)
        .body(optout_body)
        .await
        .assert_status(200);

    // Subsequent template send must be blocked
    let tpl_after = retention::send_template_message(
        firm.id,
        thread.id,
        Some(staff.id),
        "aviso_consulta",
        "pt_BR",
        &[],
        &client_dyn,
    )
    .await;
    assert!(tpl_after.is_err());

    Ok(())
}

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
async fn erasure_export_and_key_rotation(_app: Application) -> laravel::Result<()> {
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
    _app: Application,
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

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn known_contact_provider_error_non_json_and_post_parar_handover(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([
        Err(LlmError::Timeout),
        Ok(AgentCompletion {
            content: "RAW NON JSON OUTPUT THAT MUST NOT LEAK".to_string(),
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
        waba_id: "waba-err".to_string(),
        phone_number_id: "pn-err".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let client = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente Erro".to_string(),
        phone: Some("+55 11 94444-6666".to_string()),
    })
    .await?;

    let now_secs = laravel::now().timestamp().as_second();
    // 1. Provider error on known-contact -> capture recorded, 1 handover task, fallback sent.
    let err_body = webhook_payload("pn-err", "wamid.err1", "5511944446666", "Ajuda urgente", now_secs);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &err_body))
        .body(err_body)
        .await
        .assert_status(200);

    assert_eq!(
        app::models::ChannelCaptureEntry::query()
            .filter(
                app::models::ChannelCaptureEntry::firm_id.eq(firm.id)
                    & app::models::ChannelCaptureEntry::contact_id.eq(client.id)
            )
            .count()
            .await?,
        1
    );
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
            .count()
            .await?,
        1
    );

    // 2. Non-JSON model output -> never sent raw; fallback sent; handover task still deduped to 1.
    let non_json_body = webhook_payload("pn-err", "wamid.err2", "5511944446666", "Outra dúvida", now_secs + 1);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header(
            "x-hub-signature-256",
            sign_payload("meta-app-secret-123", &non_json_body),
        )
        .body(non_json_body)
        .await
        .assert_status(200);

    let sent_after_2 = fake_wa.sent.lock().unwrap().clone();
    assert_eq!(sent_after_2.len(), 2);
    assert!(!sent_after_2[1].body.contains("RAW NON JSON OUTPUT"));
    assert!(
        sent_after_2[1]
            .body
            .contains("atendimento automático está indisponível")
    );
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
            .count()
            .await?,
        1
    );

    // 3. PARAR then message after PARAR -> stored and flagged to staff, no reply, no LLM.
    let parar_body = webhook_payload("pn-err", "wamid.err3", "5511944446666", "  parár!! ", now_secs + 2);
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &parar_body))
        .body(parar_body)
        .await
        .assert_status(200);
    let sent_after_parar = fake_wa.sent.lock().unwrap().len();

    let post_parar = webhook_payload(
        "pn-err",
        "wamid.err4",
        "5511944446666",
        "Preciso de retorno humano",
        now_secs + 3,
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &post_parar))
        .body(post_parar)
        .await
        .assert_status(200);

    assert_eq!(fake_wa.sent.lock().unwrap().len(), sent_after_parar);
    assert_eq!(scripted.requests().len(), 2);
    let stored_post = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm.id) & WhatsappMessage::wamid.eq(Some("wamid.err4".to_string())))
        .first()
        .await?;
    assert!(stored_post.is_some());

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn reclaim_stuck_events_and_opt_out_keywords(_app: Application) -> laravel::Result<()> {
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("SAIR"));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("  parár!! "));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("STOP."));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("Cancelar"));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("descadastrar"));
    assert!(!app::services::whatsapp::webhook::is_opt_out_keyword(
        "quero sair agora"
    ));

    let firm = create!(Firm::factory() {}).await?;
    let ev_requeue = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.stuck.1".to_string(),
        phone_number_id: "pn-s".to_string(),
        payload_encrypted: "{}".to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processing".to_string(),
        attempts: 1,
    })
    .await?;
    let ev_fail = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.stuck.2".to_string(),
        phone_number_id: "pn-s".to_string(),
        payload_encrypted: "{}".to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processing".to_string(),
        attempts: MAX_WEBHOOK_ATTEMPTS,
    })
    .await?;
    laravel::db::query!(
        "UPDATE whatsapp_webhook_events SET updated_at = now() - INTERVAL '15 minutes'
         WHERE id IN ({ev_requeue.id}, {ev_fail.id})"
    )
    .update()
    .await?;

    let reclaimed = app::services::whatsapp::webhook::reclaim_stuck_events(firm.id).await?;
    assert_eq!(reclaimed, 1);
    assert_eq!(
        WhatsappWebhookEvent::find_or_fail(ev_requeue.id).await?.status,
        "queued"
    );
    assert_eq!(WhatsappWebhookEvent::find_or_fail(ev_fail.id).await?.status, "failed");

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn adm_ownership_check_disconnect_and_sweep(app: Application) -> laravel::Result<()> {
    #[derive(Clone)]
    struct OwnershipTransport {
        status: u16,
        body: Vec<u8>,
    }
    impl app::services::whatsapp::WhatsappTransport for OwnershipTransport {
        fn post_json<'a>(
            &'a self,
            _url: &'a str,
            _bearer_token: &'a str,
            _body: &'a serde_json::Value,
        ) -> app::services::whatsapp::BoxFuture<
            'a,
            Result<app::services::whatsapp::meta::TransportResponse, WhatsappError>,
        > {
            Box::pin(async {
                Ok(app::services::whatsapp::meta::TransportResponse {
                    status: 200,
                    content_type: Some("application/json".to_string()),
                    body: br#"{"messages":[{"id":"wamid.ok"}]}"#.to_vec(),
                })
            })
        }
        fn get_bytes<'a>(
            &'a self,
            _url: &'a str,
            _bearer_token: &'a str,
        ) -> app::services::whatsapp::BoxFuture<
            'a,
            Result<app::services::whatsapp::meta::TransportResponse, WhatsappError>,
        > {
            let status = self.status;
            let body = self.body.clone();
            Box::pin(async move {
                Ok(app::services::whatsapp::meta::TransportResponse {
                    status,
                    content_type: Some("application/json".to_string()),
                    body,
                })
            })
        }
    }

    let firm = create!(Firm::factory() {}).await?;
    let firm_other = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    create!(WhatsappConnection {
        firm_id: firm_other.id,
        waba_id: "waba-other".to_string(),
        phone_number_id: "pn-claimed".to_string(),
        access_token_encrypted: "tok-other".to_string(),
        verify_token_encrypted: "ver-other".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    // Cross-firm collision returns generic error (no "outro escritório" oracle).
    let res_dup = app
        .post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .json(serde_json::json!({
            "waba_id": "waba-1",
            "phone_number_id": "pn-claimed",
            "access_token": "tok-1",
            "verify_token": "ver-1"
        }))
        .await;
    res_dup.assert_status(422);
    assert!(!res_dup.text().contains("outro escritório"));

    // Ownership check failure blocks save.
    app.swap(app::services::whatsapp::WhatsappTransportOverride(Some(Arc::new(
        OwnershipTransport {
            status: 401,
            body: br#"{"error":{"message":"Invalid OAuth access token","code":190}}"#.to_vec(),
        },
    ))));
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .json(serde_json::json!({
            "waba_id": "waba-1",
            "phone_number_id": "pn-owned",
            "access_token": "bad-tok",
            "verify_token": "ver-1"
        }))
        .await
        .assert_status(422);

    // Ownership check fails closed on 200 response missing "id".
    app.swap(app::services::whatsapp::WhatsappTransportOverride(Some(Arc::new(
        OwnershipTransport {
            status: 200,
            body: br#"{}"#.to_vec(),
        },
    ))));
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .json(serde_json::json!({
            "waba_id": "waba-1",
            "phone_number_id": "pn-owned",
            "access_token": "tok-missing-id",
            "verify_token": "ver-1"
        }))
        .await
        .assert_status(422);

    // Ownership check success saves connection.
    app.swap(app::services::whatsapp::WhatsappTransportOverride(Some(Arc::new(
        OwnershipTransport {
            status: 200,
            body: br#"{"id":"pn-owned"}"#.to_vec(),
        },
    ))));
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .json(serde_json::json!({
            "waba_id": "waba-1",
            "phone_number_id": "pn-owned",
            "access_token": "good-tok",
            "verify_token": "ver-1"
        }))
        .await
        .assert_status(302);

    // Disconnect deletes encrypted access token and refuses staff reply & job processing.
    app.delete(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .await
        .assert_status(302);
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    assert_eq!(conn.status, "disconnected");
    assert!(conn.access_token_encrypted.as_str().is_empty());

    let thread = create!(WhatsappThread {
        firm_id: firm.id,
        phone_hash: "disc-hash".to_string(),
        phone_encrypted: "+5511955550000".to_string(),
        window_expires_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let fake_wa: Arc<dyn WhatsappClient> = Arc::new(FakeWhatsappClient::new("ver-1"));
    assert!(
        retention::send_manual_reply(firm.id, thread.id, admin.id, "Olá", &fake_wa)
            .await
            .is_err()
    );

    // SweepWhatsapp deletes old processed events (>30d), old messages (>24m), and old inactive threads (>24m).
    let old_ev = create!(WhatsappWebhookEvent {
        firm_id: firm.id,
        wamid: "wamid.old.sweep".to_string(),
        phone_number_id: "pn-owned".to_string(),
        payload_encrypted: "{}".to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;
    laravel::db::query!(
        "UPDATE whatsapp_webhook_events SET processed_at = now() - INTERVAL '31 days', updated_at = now() - INTERVAL '31 days' WHERE id = {old_ev.id}"
    )
    .update()
    .await?;

    let old_thread = create!(WhatsappThread {
        firm_id: firm.id,
        phone_hash: "old-thread-hash".to_string(),
        phone_encrypted: "+5511900001111".to_string(),
    })
    .await?;
    let old_msg = create!(WhatsappMessage {
        firm_id: firm.id,
        thread_id: old_thread.id,
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Antiga".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;
    laravel::db::query!(
        "UPDATE whatsapp_messages SET event_timestamp = now() - INTERVAL '25 months' WHERE id = {old_msg.id}"
    )
    .update()
    .await?;
    laravel::db::query!(
        "UPDATE whatsapp_threads SET last_message_at = now() - INTERVAL '25 months', updated_at = now() - INTERVAL '25 months' WHERE id = {old_thread.id}"
    )
    .update()
    .await?;

    let swept = retention::sweep_expired().await?;
    assert!(swept.webhook_events_deleted >= 1);
    assert!(swept.messages_deleted >= 1);
    assert!(swept.threads_deleted >= 1);
    assert!(WhatsappWebhookEvent::find(old_ev.id).await?.is_none());
    assert!(WhatsappMessage::find(old_msg.id).await?.is_none());
    assert!(WhatsappThread::find(old_thread.id).await?.is_none());

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn hourly_turn_rate_limit_caps_llm_calls(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-rl".to_string(),
        phone_number_id: "pn-rl".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let client = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente Flood".to_string(),
        phone: Some("+55 11 98888-7777".to_string()),
    })
    .await?;
    let _ = client;

    let now = laravel::now();
    let bucket_epoch = now.timestamp().as_second() - now.timestamp().as_second().rem_euclid(3600);
    let bucket_start = laravel::time::Timestamp::from_second(bucket_epoch).unwrap();
    let phone_hash = app::services::whatsapp::webhook::phone_hash_for_firm(firm.id, "+5511988887777");
    laravel::db::query!(
        "INSERT INTO whatsapp_hourly_turn_caps (firm_id, phone_hash, bucket_start, turn_count)
         VALUES ({firm.id}, {phone_hash}, {bucket_start}, 20)"
    )
    .insert()
    .await?;

    let body = webhook_payload(
        "pn-rl",
        "wamid.rl21",
        "5511988887777",
        "Mensagem 21",
        now.timestamp().as_second(),
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body))
        .body(body)
        .await
        .assert_status(200);

    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    assert!(
        fake_wa.sent.lock().unwrap()[0]
            .body
            .contains("atendimento automático está indisponível")
    );
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn privacy_notice_claim_is_atomic_across_sequential_calls(_app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let mut thread = create!(WhatsappThread {
        firm_id: firm.id,
        phone_hash: "atomic-notice-hash".to_string(),
        phone_encrypted: "+5511977778888".to_string(),
    })
    .await?;

    let first = app::services::whatsapp::assistant::claim_privacy_notice(firm.id, &mut thread).await?;
    let second = app::services::whatsapp::assistant::claim_privacy_notice(firm.id, &mut thread).await?;
    assert!(first);
    assert!(!second);

    Ok(())
}
