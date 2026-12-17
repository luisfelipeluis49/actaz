use app::models::{Contact, Firm, Task, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, LlmError};
use app::services::whatsapp::meta::WhatsappError;
use app::services::whatsapp::webhook::MAX_WEBHOOK_ATTEMPTS;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, enable_firm_ai, seed_user_with_permission, sign_payload,
    webhook_payload,
};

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
