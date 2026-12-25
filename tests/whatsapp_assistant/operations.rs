use app::models::{Firm, User, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::LlmError;
use app::services::whatsapp::meta::WhatsappError;
use app::services::whatsapp::webhook::MAX_WEBHOOK_ATTEMPTS;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, completion, connect_whatsapp, crm_task_count, deliver_webhook,
    enable_firm_ai, seed_client, seed_user_with_permission, webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn known_contact_provider_error_non_json_and_post_parar_handover(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([
        Err(LlmError::Timeout),
        Ok(completion("RAW NON JSON OUTPUT THAT MUST NOT LEAK")),
    ]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    connect_whatsapp(firm.id, "waba-err", "pn-err", "tok", "verify-secret").await?;
    let client = seed_client(firm.id, "Cliente Erro", "+55 11 94444-6666").await?;

    let now_secs = laravel::now().timestamp().as_second();
    assert_provider_error_records_capture(&app, firm.id, client.id, now_secs).await?;
    assert_non_json_output_is_never_sent(&app, &fake_wa, firm.id, now_secs + 1).await?;
    assert_message_after_parar_is_stored_only(&app, &fake_wa, &scripted, firm.id, now_secs + 2).await
}

/// 1. Provider error on known-contact -> capture recorded, 1 handover task, fallback sent.
async fn assert_provider_error_records_capture(
    app: &Application,
    firm_id: i64,
    client_id: i64,
    now_secs: i64,
) -> laravel::Result<()> {
    let err_body = webhook_payload("pn-err", "wamid.err1", "5511944446666", "Ajuda urgente", now_secs);
    deliver_webhook(app, err_body).await;

    assert_eq!(
        app::models::ChannelCaptureEntry::query()
            .filter(
                app::models::ChannelCaptureEntry::firm_id.eq(firm_id)
                    & app::models::ChannelCaptureEntry::contact_id.eq(client_id)
            )
            .count()
            .await?,
        1
    );
    assert_eq!(crm_task_count(firm_id).await?, 1);
    Ok(())
}

/// 2. Non-JSON model output -> never sent raw; fallback sent; handover task still deduped to 1.
async fn assert_non_json_output_is_never_sent(
    app: &Application,
    fake_wa: &FakeWhatsappClient,
    firm_id: i64,
    timestamp: i64,
) -> laravel::Result<()> {
    let non_json_body = webhook_payload("pn-err", "wamid.err2", "5511944446666", "Outra dúvida", timestamp);
    deliver_webhook(app, non_json_body).await;

    let sent_after_2 = fake_wa.sent.lock().unwrap().clone();
    assert_eq!(sent_after_2.len(), 2);
    assert!(!sent_after_2[1].body.contains("RAW NON JSON OUTPUT"));
    assert!(
        sent_after_2[1]
            .body
            .contains("Uma pessoa da nossa equipe vai responder")
    );
    assert_eq!(crm_task_count(firm_id).await?, 1);
    Ok(())
}

/// 3. PARAR then message after PARAR -> stored and flagged to staff, no reply, no LLM.
async fn assert_message_after_parar_is_stored_only(
    app: &Application,
    fake_wa: &FakeWhatsappClient,
    scripted: &ScriptedProvider,
    firm_id: i64,
    timestamp: i64,
) -> laravel::Result<()> {
    let parar_body = webhook_payload("pn-err", "wamid.err3", "5511944446666", "  parár!! ", timestamp);
    deliver_webhook(app, parar_body).await;
    let sent_after_parar = fake_wa.sent.lock().unwrap().len();

    let post_parar = webhook_payload(
        "pn-err",
        "wamid.err4",
        "5511944446666",
        "Preciso de retorno humano",
        timestamp + 1,
    );
    deliver_webhook(app, post_parar).await;

    assert_eq!(fake_wa.sent.lock().unwrap().len(), sent_after_parar);
    assert_eq!(scripted.requests().len(), 2);
    let stored_post = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::wamid.eq(Some("wamid.err4".to_string())))
        .first()
        .await?;
    assert!(stored_post.is_some());

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn reclaim_stuck_events_and_opt_out_keywords(_: Application) -> laravel::Result<()> {
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("SAIR"));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("  parár!! "));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("STOP."));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("Cancelar"));
    assert!(app::services::whatsapp::webhook::is_opt_out_keyword("descadastrar"));
    assert!(!app::services::whatsapp::webhook::is_opt_out_keyword(
        "quero sair agora"
    ));

    let firm = create!(Firm::factory() {}).await?;
    let ev_requeue = processing_event(firm.id, "wamid.stuck.1", 1).await?;
    let ev_fail = processing_event(firm.id, "wamid.stuck.2", MAX_WEBHOOK_ATTEMPTS).await?;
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

async fn processing_event(firm_id: i64, wamid: &str, attempts: i32) -> laravel::Result<WhatsappWebhookEvent> {
    create!(WhatsappWebhookEvent {
        firm_id: firm_id,
        wamid: wamid.to_string(),
        phone_number_id: "pn-s".to_string(),
        payload_encrypted: "{}".to_string(),
        event_timestamp: laravel::now().timestamp(),
        status: "processing".to_string(),
        attempts: attempts,
    })
    .await
}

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
    ) -> app::services::whatsapp::BoxFuture<'a, Result<app::services::whatsapp::meta::TransportResponse, WhatsappError>>
    {
        Box::pin(async {
            Ok(app::services::whatsapp::meta::TransportResponse {
                status: 200,
                content_type: Some("application/json".to_string()),
                location: None,
                body: br#"{"messages":[{"id":"wamid.ok"}]}"#.to_vec(),
            })
        })
    }

    fn get_bytes<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
    ) -> app::services::whatsapp::BoxFuture<'a, Result<app::services::whatsapp::meta::TransportResponse, WhatsappError>>
    {
        let status = self.status;
        let body = self.body.clone();
        Box::pin(async move {
            Ok(app::services::whatsapp::meta::TransportResponse {
                status,
                content_type: Some("application/json".to_string()),
                location: None,
                body,
            })
        })
    }
}

fn use_ownership_transport(app: &Application, status: u16, body: &[u8]) {
    app.swap(app::services::whatsapp::WhatsappTransportOverride(Some(Arc::new(
        OwnershipTransport {
            status,
            body: body.to_vec(),
        },
    ))));
}

async fn save_connection(
    app: &Application,
    firm_id: i64,
    admin: &User,
    phone_number_id: &str,
    access_token: &str,
) -> laravel::testing::TestResponse {
    app.post(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .json(serde_json::json!({
            "waba_id": "waba-1",
            "phone_number_id": phone_number_id,
            "access_token": access_token,
            "verify_token": "ver-1"
        }))
        .await
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn adm_ownership_check_disconnect_and_sweep(app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let firm_other = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    connect_whatsapp(firm_other.id, "waba-other", "pn-claimed", "tok-other", "ver-other").await?;

    // Cross-firm collision returns generic error (no "outro escritório" oracle).
    let res_dup = save_connection(&app, firm.id, &admin, "pn-claimed", "tok-1").await;
    res_dup.assert_status(422);
    assert!(!res_dup.text().contains("outro escritório"));

    // Ownership check failure blocks save.
    use_ownership_transport(
        &app,
        401,
        br#"{"error":{"message":"Invalid OAuth access token","code":190}}"#,
    );
    save_connection(&app, firm.id, &admin, "pn-owned", "bad-tok")
        .await
        .assert_status(422);

    // Ownership check fails closed on 200 response missing "id".
    use_ownership_transport(&app, 200, br#"{}"#);
    save_connection(&app, firm.id, &admin, "pn-owned", "tok-missing-id")
        .await
        .assert_status(422);

    // Ownership check success saves connection.
    use_ownership_transport(&app, 200, br#"{"id":"pn-owned"}"#);
    save_connection(&app, firm.id, &admin, "pn-owned", "good-tok")
        .await
        .assert_status(302);

    assert_disconnect_refuses_replies(&app, firm.id, &admin).await?;
    assert_sweep_deletes_old_rows(firm.id).await
}

/// Disconnect deletes encrypted access token and refuses staff reply & job processing.
async fn assert_disconnect_refuses_replies(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    app.delete(format!("/adm/whatsapp/{firm_id}"))
        .acting_as(admin)
        .await
        .assert_status(302);
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first_or_fail()
        .await?;
    assert_eq!(conn.status, "disconnected");
    assert!(conn.access_token_encrypted.as_str().is_empty());

    let thread = create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: "disc-hash".to_string(),
        phone_encrypted: "+5511955550000".to_string(),
        window_expires_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let fake_wa: Arc<dyn WhatsappClient> = Arc::new(FakeWhatsappClient::new("ver-1"));
    assert!(
        retention::send_manual_reply(firm_id, thread.id, admin.id, "Olá", &fake_wa)
            .await
            .is_err()
    );
    Ok(())
}

/// SweepWhatsapp deletes old processed events (>30d), old messages (>24m), and old inactive threads (>24m).
async fn assert_sweep_deletes_old_rows(firm_id: i64) -> laravel::Result<()> {
    let old_ev = seed_old_processed_event(firm_id).await?;
    let (old_thread, old_msg) = seed_old_thread_with_message(firm_id).await?;

    let swept = retention::sweep_expired().await?;
    assert!(swept.webhook_events_deleted >= 1);
    assert!(swept.messages_deleted >= 1);
    assert!(swept.threads_deleted >= 1);
    assert!(WhatsappWebhookEvent::find(old_ev.id).await?.is_none());
    assert!(WhatsappMessage::find(old_msg.id).await?.is_none());
    assert!(WhatsappThread::find(old_thread.id).await?.is_none());

    Ok(())
}

async fn seed_old_processed_event(firm_id: i64) -> laravel::Result<WhatsappWebhookEvent> {
    let old_ev = create!(WhatsappWebhookEvent {
        firm_id: firm_id,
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
    Ok(old_ev)
}

async fn seed_old_thread_with_message(firm_id: i64) -> laravel::Result<(WhatsappThread, WhatsappMessage)> {
    let old_thread = create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: "old-thread-hash".to_string(),
        phone_encrypted: "+5511900001111".to_string(),
    })
    .await?;
    let old_msg = create!(WhatsappMessage {
        firm_id: firm_id,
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
    Ok((old_thread, old_msg))
}
