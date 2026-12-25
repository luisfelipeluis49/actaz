use app::models::{Firm, User, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride, retention};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use std::sync::Arc;

use super::{app_with_whatsapp, connect_whatsapp, deliver_webhook, seed_user_with_permission, webhook_payload};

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

    assert_signature_and_replay_rules(&app, firm.id).await?;
    assert_unknown_number_is_ignored(&app).await
}

/// Steps 2-4: bad signatures are refused, a valid one is processed once even when replayed.
async fn assert_signature_and_replay_rules(app: &Application, firm_id: i64) -> laravel::Result<()> {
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
    deliver_webhook(app, body.clone()).await;

    // 4. Idempotent replay (same wamid) -> still 200, only 1 event & 1 inbound message
    deliver_webhook(app, body).await;
    assert_one_processed_event_and_inbound_message(firm_id).await
}

async fn assert_one_processed_event_and_inbound_message(firm_id: i64) -> laravel::Result<()> {
    let events = WhatsappWebhookEvent::query()
        .filter(WhatsappWebhookEvent::firm_id.eq(firm_id))
        .get()
        .await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].status, "processed");

    let inbound_msgs = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::direction.eq("inbound"))
        .get()
        .await?;
    assert_eq!(inbound_msgs.len(), 1);
    Ok(())
}

/// 5. Unknown phone_number_id -> 200, 0 events
async fn assert_unknown_number_is_ignored(app: &Application) -> laravel::Result<()> {
    let unknown_body = webhook_payload(
        "pn-unknown",
        "wamid.unknown",
        "5511977776666",
        "Oi",
        laravel::now().timestamp().as_second(),
    );
    deliver_webhook(app, unknown_body).await;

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

    assert_an_empty_form_is_refused_in_portuguese(&app, &admin_a, firm_a.id).await;
    assert_saved_tokens_are_never_returned(&app, &admin_a, firm_a.id).await;
    assert_revision_is_required_on_update(&app, &admin_a, firm_a.id).await;

    assert_cross_firm_thread_is_404(&app, &admin_a, firm_b.id).await
}

/// Cross-firm thread access -> 404
async fn assert_cross_firm_thread_is_404(app: &Application, admin: &User, other_firm_id: i64) -> laravel::Result<()> {
    let thread_b = create!(WhatsappThread {
        firm_id: other_firm_id,
        phone_hash: "hash-b".to_string(),
        phone_encrypted: "5511900000001".to_string(),
    })
    .await?;
    app.get(format!("/erp/crm/whatsapp/{}", thread_b.id))
        .acting_as(admin)
        .await
        .assert_status(404);

    Ok(())
}

/// The required fields are refused with the screen's own words.
async fn assert_an_empty_form_is_refused_in_portuguese(app: &Application, admin: &User, firm_id: i64) {
    app.post(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .json(json!({"waba_id": "", "phone_number_id": " "}))
        .await
        .assert_invalid_messages(&[
            ("waba_id", "Informe o ID da conta comercial (WABA ID)."),
            (
                "phone_number_id",
                "Informe o ID do número de telefone (Phone Number ID).",
            ),
        ]);
}

/// Admin A saves firm A connection -> token never returned
async fn assert_saved_tokens_are_never_returned(app: &Application, admin: &User, firm_id: i64) {
    app.post(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
            "display_phone_number": "+55 11 91111-2222",
            "access_token": "super-secret-sys-token",
            "verify_token": "super-secret-verify",
        }))
        .await
        .assert_redirect();

    let page_res = app.get("/adm/whatsapp").acting_as(admin).await;
    page_res.assert_status(200);
    let body_text = page_res.text();
    assert!(!body_text.contains("super-secret-sys-token"));
    assert!(!body_text.contains("super-secret-verify"));
}

async fn assert_revision_is_required_on_update(app: &Application, admin: &User, firm_id: i64) {
    // Updating existing connection without expected_revision -> 422
    app.post(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
        }))
        .await
        .assert_status(422);

    // Updating existing connection with stale expected_revision -> 422
    app.post(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .json(json!({
            "waba_id": "waba-a",
            "phone_number_id": "pn-a",
            "expected_revision": 99,
        }))
        .await
        .assert_status(422);
}

#[laravel::test(app = app_with_whatsapp)]
async fn window_template_and_opt_out_rules(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));

    let firm = create!(Firm::factory() {}).await?;
    let staff = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    connect_whatsapp(firm.id, "waba-w", "pn-w", "tok", "verify-secret").await?;

    let now_secs = laravel::now().timestamp().as_second();
    let past_exp = Timestamp::from_second(now_secs - 3600).unwrap();
    let future_exp = Timestamp::from_second(now_secs + 3600).unwrap();

    // Thread with expired window and no opt-in
    let mut thread = seed_window_thread(firm.id, past_exp).await?;

    // Free-form reply outside 24h window -> 422
    post_reply(&app, &staff, thread.id, "Tentativa fora da janela")
        .await
        .assert_status(422);

    // Template without opt-in -> Err
    let client: Arc<dyn WhatsappClient> = fake_wa.clone();
    assert_template_refused(&client, &staff, &thread, "pt_BR").await;

    record_opt_in_and_open_window(&mut thread, future_exp).await?;

    // Non-pt_BR template -> Err
    assert_template_refused(&client, &staff, &thread, "en_US").await;

    assert_template_and_manual_reply_succeed(&app, &fake_wa, &staff, &thread).await?;
    deliver_opt_out(&app).await;

    // Subsequent template send must be blocked
    assert_template_refused(&client, &staff, &thread, "pt_BR").await;

    Ok(())
}

async fn assert_template_refused(
    client: &Arc<dyn WhatsappClient>,
    staff: &User,
    thread: &WhatsappThread,
    language: &str,
) {
    let sent = send_template(thread.firm_id, thread.id, staff.id, client, language, &[]).await;
    assert!(sent.is_err());
}

/// Record opt-in and open 24h window
async fn record_opt_in_and_open_window(
    thread: &mut WhatsappThread,
    window_expires_at: Timestamp,
) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    update!(thread {
        opted_in_at: Some(now_ts),
        window_expires_at: Some(window_expires_at),
    })
    .await?;
    Ok(())
}

/// Opt-out "SAIR", after the opt-in.
async fn deliver_opt_out(app: &Application) {
    let optout_at = laravel::now().timestamp().as_second() + 1;
    let optout_body = webhook_payload("pn-w", "wamid.sair", "5511988881111", "SAIR", optout_at);
    deliver_webhook(app, optout_body).await;
}

async fn assert_template_and_manual_reply_succeed(
    app: &Application,
    fake_wa: &Arc<FakeWhatsappClient>,
    staff: &User,
    thread: &WhatsappThread,
) -> laravel::Result<()> {
    // Valid pt_BR template -> succeeds
    let client_dyn: Arc<dyn WhatsappClient> = fake_wa.clone();
    let params = ["10/12/2026".to_string()];
    let tpl_ok = send_template(thread.firm_id, thread.id, staff.id, &client_dyn, "pt_BR", &params).await?;
    assert_eq!(tpl_ok.message_type, "template");
    assert_eq!(fake_wa.sent_templates.lock().unwrap().len(), 1);

    // Valid manual reply inside 24h window -> succeeds
    post_reply(app, staff, thread.id, "Olá, já vamos te atender.")
        .await
        .assert_redirect();
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    Ok(())
}

async fn seed_window_thread(firm_id: i64, window_expires_at: Timestamp) -> laravel::Result<WhatsappThread> {
    let normalized_win_phone = normalize_whatsapp_phone("5511988881111");
    create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: phone_hash_for_firm(firm_id, &normalized_win_phone)?,
        phone_encrypted: normalized_win_phone,
        window_expires_at: Some(window_expires_at),
    })
    .await
}

async fn post_reply(app: &Application, staff: &User, thread_id: i64, body: &str) -> laravel::testing::TestResponse {
    app.post(format!("/erp/crm/whatsapp/{thread_id}/reply"))
        .acting_as(staff)
        .json(json!({ "body": body }))
        .await
}

async fn send_template(
    firm_id: i64,
    thread_id: i64,
    staff_id: i64,
    client: &Arc<dyn WhatsappClient>,
    language: &str,
    params: &[String],
) -> laravel::Result<WhatsappMessage> {
    retention::send_template_message(
        firm_id,
        thread_id,
        Some(staff_id),
        "aviso_consulta",
        language,
        params,
        client,
    )
    .await
}
