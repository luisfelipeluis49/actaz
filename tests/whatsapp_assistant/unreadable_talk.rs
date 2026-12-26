//! One conversation, message or webhook event that no key opens takes nothing away from the others (#519).

use app::models::{ActivityLog, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::whatsapp::retention;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::app_with_whatsapp_and_gemini;
use super::kept_apart::{ANSWER, Talk};
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, lose, stored, text};

/// `PHONE` as the conversation keeps it.
const SAVED_PHONE: &str = "+5511966665555";

async fn thread(talk: &Talk) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::contact_id.eq(Some(talk.client.id)))
        .first_or_fail()
        .await
}

/// Somebody who is no contact, without a linked name: the inbox shows what WhatsApp sent.
async fn stranger(talk: &Talk) -> laravel::Result<WhatsappThread> {
    create!(WhatsappThread {
        firm_id: talk.firm.id,
        phone_hash: "hash-of-a-stranger",
        phone_encrypted: "5511900001111".to_string(),
        contact_name_encrypted: Some("Pessoa Nova".to_string()),
        last_message_at: Some(laravel::now().timestamp()),
    })
    .await
}

async fn send(talk: &Talk, thread_id: i64, body: &str) -> laravel::testing::TestResponse {
    talk.app
        .post(format!("/erp/crm/whatsapp/{thread_id}/reply"))
        .acting_as(&talk.admin)
        .json(json!({ "body": body }))
        .await
}

async fn the_lost_thread_opens(talk: &Talk, thread_id: i64) {
    talk.app
        .get(format!("/erp/crm/whatsapp/{thread_id}"))
        .acting_as(&talk.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("active_thread.display_name", PLACEHOLDER)
        .equals("active_thread.phone", PLACEHOLDER)
        .equals("active_thread.number_left", false);
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn the_inbox_opens_and_names_what_is_lost(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    talk.asks(0, "Como está meu processo?", ANSWER).await;
    let healthy = thread(&talk).await?;
    let message = WhatsappMessage::query()
        .filter(WhatsappMessage::thread_id.eq(healthy.id) & WhatsappMessage::direction.eq("inbound"))
        .first_or_fail()
        .await?;
    lose("whatsapp_messages", "body_encrypted", message.id).await?;
    let lost = stranger(&talk).await?;
    lose("whatsapp_threads", "phone_encrypted", lost.id).await?;
    lose("whatsapp_threads", "contact_name_encrypted", lost.id).await?;

    let page = talk
        .app
        .get(format!("/erp/crm/whatsapp/{}", healthy.id))
        .acting_as(&talk.admin)
        .await;
    page.assert_ok().assert_nothing_reported();
    let props = page.assert_inertia();
    props
        .has_count("threads", 2)
        .equals("active_thread.phone", SAVED_PHONE)
        .equals("messages.0.body", PLACEHOLDER)
        .equals("messages.1.body", "Seu processo está em andamento.");
    page.assert_see("Carlos Cliente");

    the_lost_thread_opens(&talk, lost.id).await;
    let exported = retention::export_for_contact(talk.firm.id, talk.client.id).await?;
    assert_eq!(exported[0].messages[0].body, NOT_READABLE);
    assert_eq!(exported[0].phone, SAVED_PHONE);
    Ok(())
}

/// Nothing goes out without the number. It comes back with the next message of the same person, and nobody is taken for
/// a new owner of the number.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_lost_number_stops_only_the_sending_and_comes_back(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    talk.asks(1, "Como está meu processo?", ANSWER).await;
    let id = thread(&talk).await?.id;
    let lost = lose("whatsapp_threads", "phone_encrypted", id).await?;
    let sent = talk.whatsapp.sent.lock().unwrap().len();

    send(&talk, id, "Bom dia").await.assert_invalid(&["body"]);
    assert_eq!(talk.whatsapp.sent.lock().unwrap().len(), sent, "nothing was sent");
    assert_eq!(stored("whatsapp_threads", "phone_encrypted", id).await?, Some(lost));

    let (_, answer) = talk.asks(2, "E agora?", ANSWER).await;
    assert_eq!(answer, "Seu processo está em andamento.");
    let after = thread(&talk).await?;
    assert_eq!((after.id, text(&after.phone_encrypted)), (id, SAVED_PHONE));
    let left = ActivityLog::query()
        .filter(ActivityLog::action.eq("whatsapp.thread.number_left"))
        .count()
        .await?;
    assert_eq!(left, 0);
    Ok(())
}

/// The lost message stays as failed and its conversation waits for a person. The next message is answered.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_lost_event_does_not_stop_the_next_one(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    talk.asks(1, "Como está meu processo?", ANSWER).await;
    let before = thread(&talk).await?;
    assert!(!before.needs_human_attention);
    let event = create!(WhatsappWebhookEvent {
        firm_id: talk.firm.id,
        wamid: "wamid.lost",
        phone_number_id: "pn-ka",
        phone_hash: Some(before.phone_hash.clone()),
        payload_encrypted: "{}".to_string(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;
    lose("whatsapp_webhook_events", "payload_encrypted", event.id).await?;

    let (_, answer) = talk.asks(2, "E agora?", ANSWER).await;
    assert_eq!(answer, "Seu processo está em andamento.");
    let event = WhatsappWebhookEvent::find_or_fail(event.id).await?;
    assert_eq!(event.status, "failed");
    assert!(thread(&talk).await?.needs_human_attention);
    Ok(())
}

/// A message with exactly these words is kept in quotation marks; a member who types them is asked for others.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn the_words_of_the_notice_are_no_fault(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    talk.asks(1, PLACEHOLDER, ANSWER).await;
    let id = thread(&talk).await?.id;
    let message = WhatsappMessage::query()
        .filter(WhatsappMessage::thread_id.eq(id) & WhatsappMessage::direction.eq("inbound"))
        .first_or_fail()
        .await?;
    assert_eq!(text(&message.body_encrypted), format!("“{PLACEHOLDER}”"));

    let sent = talk.whatsapp.sent.lock().unwrap().len();
    send(&talk, id, PLACEHOLDER).await.assert_invalid(&["body"]);
    assert_eq!(talk.whatsapp.sent.lock().unwrap().len(), sent, "nothing was sent");
    Ok(())
}
