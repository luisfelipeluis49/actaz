//! A number that is no longer the one of the linked contact may belong to somebody else (#519, ADR 0060).

use app::models::{ActivityLog, Contact, User, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use app::services::whatsapp::retention;
use app::services::{client_registration, contact_match_keys};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

use super::kept_apart::{ANSWER, NOTE, Talk};
use super::{app_with_whatsapp_and_gemini, find_or_create_profile, grant_permission};
use crate::common::encrypted::{plain, text};

const INTAKE: &str = r#"{"reply":"Qual é o seu nome?","name":"Paula Nova","subject":null,"urgency":null,"handover":false,"confidence":"high"}"#;

/// Staff type another phone at the client, in the form of the client.
async fn change_phone(talk: &Talk, contact: &Contact, phone: &str) -> laravel::Result<()> {
    let revision = client_registration::revision(contact.firm_id, contact.id).await?;
    let form = json!({ "kind": "person", "name": contact.name, "phone": phone, "revision": revision });
    talk.app
        .put(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&talk.admin)
        .json(form)
        .await
        .assert_redirect();
    let stored = Contact::find_or_fail(contact.id).await?.phone;
    assert_ne!(stored, contact.phone);
    Ok(())
}

async fn allow_crm(admin_profile: &str) -> laravel::Result<()> {
    let profile = find_or_create_profile(admin_profile).await?;
    for key in ["crm.contacts.view", "crm.contacts.manage", "crm.contacts.erase"] {
        grant_permission(&profile, key).await?;
    }
    Ok(())
}

async fn start(app: Application) -> laravel::Result<Talk> {
    allow_crm("Administrator").await?;
    Talk::start(app).await
}

async fn thread_of(contact_id: i64) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::contact_id.eq(Some(contact_id)))
        .first_or_fail()
        .await
}

async fn notices(thread_id: i64) -> laravel::Result<u64> {
    ActivityLog::query()
        .filter(ActivityLog::action.eq("whatsapp.thread.number_left") & ActivityLog::subject_id.eq(Some(thread_id)))
        .count()
        .await
}

/// What the contact told before they were a client, and a yes to the privacy notice that the next person never gave.
async fn remember_intake(contact_id: i64) -> laravel::Result<()> {
    let mut thread = thread_of(contact_id).await?;
    let state = json!({
        "name": "Carlos Cliente", "subject": "Divórcio", "privacy_notice_sent": true, "privacy_acknowledged": true
    });
    update!(thread {
        ai_intake_state_encrypted: Some(state.to_string())
    })
    .await?;
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn whoever_has_the_old_number_now_is_a_stranger(app: Application) -> laravel::Result<()> {
    let talk = start(app).await?;
    talk.case("ABERTO", "normal").await?;
    talk.case("RESERVADO", "confidencial").await?;
    let (prompt, _) = talk.asks(1, "Como está meu processo?", ANSWER).await;
    assert!(prompt.contains("ABERTO-titulo"));
    remember_intake(talk.client.id).await?;

    change_phone(&talk, &talk.client, "+55 11 95555-0000").await?;
    let model = std::sync::Arc::new(super::ScriptedProvider::new([]));
    let answer = talk.asks_model(2, "Oi, meu número é novo", model.clone()).await;
    assert!(model.requests().is_empty(), "first the privacy notice");
    assert!(
        answer.contains("assistente de inteligência artificial") && !answer.contains(NOTE),
        "{answer}"
    );
    let (prompt, answer) = talk.asks(3, "Quero um advogado", INTAKE).await;
    for private in ["ABERTO", "RESERVADO", "Carlos", "Divórcio"] {
        assert!(
            !prompt.contains(private) && !answer.contains(private),
            "{private}: {prompt}"
        );
    }
    assert!(!answer.contains(NOTE), "{answer}");

    assert_staff_are_told_once(&talk).await
}

async fn assert_staff_are_told_once(talk: &Talk) -> laravel::Result<()> {
    let thread = thread_of(talk.client.id).await?;
    assert!(thread.needs_human_attention, "staff have to look");
    assert_eq!(notices(thread.id).await?, 1, "once, not for each message");
    let page = talk
        .app
        .get(format!("/erp/crm/whatsapp/{}", thread.id))
        .acting_as(&talk.admin)
        .await;
    assert_eq!(
        page.assert_inertia().prop("active_thread").unwrap()["number_left"],
        true
    );
    assert_messages_are_the_strangers(talk, thread.id).await
}

/// The copy of the client's data ends where the other person begins, and that person is a lead of their own.
async fn assert_messages_are_the_strangers(talk: &Talk, thread_id: i64) -> laravel::Result<()> {
    let copy = retention::export_for_contact(talk.firm.id, talk.client.id).await?;
    let bodies: Vec<&str> = copy[0].messages.iter().map(|message| message.body.as_str()).collect();
    let first_answer = talk.whatsapp.sent.lock().unwrap()[0].body.clone();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    assert!(bodies.contains(&"Como está meu processo?") && bodies.contains(&first_answer.as_str()));
    let lead = Contact::query()
        .filter(Contact::firm_id.eq(talk.firm.id) & Contact::source.eq("whatsapp"))
        .first_or_fail()
        .await?;
    assert_eq!(lead.phone.as_deref(), Some("+5511966665555"));
    assert_eq!(lead.name, "Paula Nova");
    let theirs = WhatsappMessage::query()
        .filter(WhatsappMessage::thread_id.eq(thread_id) & WhatsappMessage::contact_id.eq(Some(lead.id)))
        .count()
        .await?;
    assert_eq!(theirs, 4, "two messages and two answers");
    let copy = retention::export_for_contact(talk.firm.id, lead.id).await?;
    assert_eq!(copy[0].messages.len(), 4, "in the copy of the other person");

    // Staff find out that both are one person after all.
    merge(talk, &talk.admin, lead.id).await;
    let (prompt, _) = talk.asks(4, "Como está meu processo?", ANSWER).await;
    assert!(prompt.contains("ABERTO-titulo"), "{prompt}");
    Ok(())
}

/// `551166665555` of Meta is `(11) 96666-5555` of the contact, also for a conversation that is linked already.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn the_ninth_digit_makes_no_stranger(app: Application) -> laravel::Result<()> {
    let talk = start(app).await?;
    talk.case("ABERTO", "normal").await?;
    talk.asks(1, "Como está meu processo?", ANSWER).await;
    db::query!("UPDATE contacts SET phone = '(11) 6666-5555' WHERE id = {talk.client.id}")
        .update()
        .await?;
    let (prompt, _) = talk.asks(2, "E agora?", ANSWER).await;
    assert!(prompt.contains("ABERTO-titulo"));
    assert_eq!(notices(thread_of(talk.client.id).await?.id).await?, 0);
    Ok(())
}

async fn merge(talk: &Talk, actor: &User, source: i64) {
    talk.app
        .post(format!("/erp/crm/contatos/{source}/mesclar"))
        .acting_as(actor)
        .json(json!({ "target_contact_id": talk.client.id }))
        .await
        .assert_redirect();
}

/// Staff said that the lead with the second number is this client. That holds until the phone of the client changes.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_merge_confirms_the_second_number_until_the_phone_changes(app: Application) -> laravel::Result<()> {
    let talk = start(app).await?;
    db::query!("UPDATE contacts SET phone = '+55 11 95555-0000' WHERE id = {talk.client.id}")
        .update()
        .await?;
    db::transaction(async |tx| contact_match_keys::recompute_for_contact(tx, talk.firm.id, talk.client.id).await)
        .await?;
    talk.case("ABERTO", "normal").await?;
    talk.asks_model(1, "Oi", std::sync::Arc::new(super::ScriptedProvider::new([])))
        .await;
    talk.asks(2, "Sou o Carlos", INTAKE).await;
    let lead = Contact::query()
        .filter(Contact::firm_id.eq(talk.firm.id) & Contact::source.eq("whatsapp"))
        .first_or_fail()
        .await?;
    merge(&talk, &talk.admin, lead.id).await;

    let (prompt, _) = talk.asks(3, "Como está meu processo?", ANSWER).await;
    assert!(prompt.contains("ABERTO-titulo"), "{prompt}");
    let thread = thread_of(talk.client.id).await?;
    assert_eq!(notices(thread.id).await?, 0);

    let client = Contact::find_or_fail(talk.client.id).await?;
    change_phone(&talk, &client, "+55 11 94444-0000").await?;
    let model = std::sync::Arc::new(super::ScriptedProvider::new([]));
    let answer = talk.asks_model(4, "E agora?", model).await;
    assert!(!answer.contains(NOTE), "{answer}");
    assert_eq!(notices(thread.id).await?, 1);
    Ok(())
}

/// A conversation in which a new person has told the assistant their name.
async fn with_a_new_person(app: Application) -> laravel::Result<(Talk, Contact)> {
    let talk = start(app).await?;
    talk.asks(1, "Como está meu processo?", ANSWER).await;
    change_phone(&talk, &talk.client, "+55 11 95555-0000").await?;
    talk.asks_model(2, "Oi", std::sync::Arc::new(super::ScriptedProvider::new([])))
        .await;
    talk.asks(3, "Sou a Paula", INTAKE).await;
    assert!(told_the_assistant(&talk).await?.unwrap().contains("Paula Nova"));
    let lead = Contact::query()
        .filter(Contact::firm_id.eq(talk.firm.id) & Contact::source.eq("whatsapp"))
        .first_or_fail()
        .await?;
    Ok((talk, lead))
}

async fn told_the_assistant(talk: &Talk) -> laravel::Result<Option<String>> {
    let state = thread_of(talk.client.id).await?.ai_intake_state_encrypted;
    Ok(plain(&state).cloned())
}

/// The conversation stays, with the messages of the old contact only.
async fn erase_the_new_person(app: Application, completely: bool) -> laravel::Result<()> {
    let (talk, lead) = with_a_new_person(app).await?;

    retention::scrub_for_contact(talk.firm.id, lead.id, completely, "[eliminado]").await?;

    let thread = thread_of(talk.client.id).await?;
    assert!(told_the_assistant(&talk).await?.is_none() && thread.contact_name_encrypted.is_none());
    let payloads = WhatsappWebhookEvent::query().filter(WhatsappWebhookEvent::firm_id.eq(talk.firm.id));
    assert_eq!(payloads.count().await?, 0);
    let copy = retention::export_for_contact(talk.firm.id, talk.client.id).await?;
    assert_eq!(copy[0].messages.len(), 2, "the old contact keeps theirs");
    let messages = WhatsappMessage::query()
        .filter(WhatsappMessage::thread_id.eq(thread.id))
        .get()
        .await?;
    assert!(!messages.iter().any(|m| text(&m.body_encrypted).contains("Paula")));
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn erasing_the_new_person_leaves_nothing_of_them(app: Application) -> laravel::Result<()> {
    erase_the_new_person(app, true).await
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn anonymizing_the_new_person_leaves_nothing_of_them(app: Application) -> laravel::Result<()> {
    erase_the_new_person(app, false).await
}
