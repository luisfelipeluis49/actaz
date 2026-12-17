use app::models::{Firm, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride, retention};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use std::sync::Arc;

use super::{app_with_whatsapp, seed_user_with_permission, sign_payload, webhook_payload};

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
