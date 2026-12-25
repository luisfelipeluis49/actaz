//! Whose number is it? Meta sends the country code without a `+` and some Brazilian numbers without the ninth digit (#519).

use std::sync::Arc;

use app::models::{ChannelCaptureEntry, Contact, Firm, WhatsappThread};
use app::services::channel_capture::is_whatsapp_opted_out;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{
    app_with_whatsapp_and_gemini, connect_whatsapp, deliver_webhook, seed_client, seed_user_with_permission,
    webhook_payload,
};

async fn connected_firm(app: &Application) -> laravel::Result<(i64, Arc<FakeWhatsappClient>)> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    let firm = create!(Firm::factory() {}).await?;
    seed_user_with_permission(firm.id, "Administrator", None).await?;
    connect_whatsapp(firm.id, "waba-num", "pn-num", "tok", "verify-secret").await?;
    Ok((firm.id, fake_wa))
}

async fn write(app: &Application, from: &str, text: &str) {
    let now = laravel::now().timestamp().as_second();
    let wamid = format!("wamid.{from}.{}", text.len());
    deliver_webhook(app, webhook_payload("pn-num", &wamid, from, text, now)).await;
}

async fn last_thread(firm_id: i64) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id))
        .order_by(WhatsappThread::id.desc())
        .first_or_fail()
        .await
}

/// Without the `+`, each of these reads as the typed number of the Brazilian contact beside it.
const STRANGERS: [(&str, &str, &str); 3] = [
    ("Singapore", "6591234567", "(65) 99123-4567"),
    ("Norway", "4791234567", "(47) 99123-4567"),
    ("Denmark", "4520123456", "(45) 2012-3456"),
];

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_foreign_sender_is_not_the_brazilian_contact(app: Application) -> laravel::Result<()> {
    let (firm_id, fake_wa) = connected_firm(&app).await?;
    for (country, from, brazilian) in STRANGERS {
        let contact = seed_client(firm_id, "Cliente Brasileiro", brazilian).await?;

        write(&app, from, "Preciso de ajuda").await;

        let thread = last_thread(firm_id).await?;
        let lead = Contact::find_or_fail(thread.contact_id.expect(country)).await?;
        assert_ne!(lead.id, contact.id, "{country}");
        assert_eq!(lead.phone, Some(format!("+{from}")), "{country}");
        assert_eq!(fake_wa.sent.lock().unwrap().last().unwrap().to_phone, from, "{country}");
    }
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_foreign_sair_leaves_the_brazilian_contact_alone(app: Application) -> laravel::Result<()> {
    let (firm_id, _) = connected_firm(&app).await?;
    for (country, from, brazilian) in STRANGERS {
        let contact = seed_client(firm_id, "Cliente Brasileiro", brazilian).await?;

        write(&app, from, "SAIR").await;

        let thread = last_thread(firm_id).await?;
        assert!(
            thread.opted_out_at.is_some() && thread.contact_id.is_none(),
            "{country}"
        );
        assert!(!is_whatsapp_opted_out(firm_id, contact.id).await?, "{country}");
    }
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_contact_with_a_foreign_number_is_found(app: Application) -> laravel::Result<()> {
    let (firm_id, _) = connected_firm(&app).await?;
    let contact = seed_client(firm_id, "Cliente de Singapura", "+65 9123 4567").await?;

    write(&app, "6591234567", "SAIR").await;

    assert_eq!(last_thread(firm_id).await?.contact_id, Some(contact.id));
    assert!(is_whatsapp_opted_out(firm_id, contact.id).await?);
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_sair_without_the_ninth_digit_reaches_the_contact(app: Application) -> laravel::Result<()> {
    let (firm_id, fake_wa) = connected_firm(&app).await?;
    let contact = seed_client(firm_id, "Maria Souza", "(31) 97777-0011").await?;

    write(&app, "553177770011", "SAIR").await;

    assert!(is_whatsapp_opted_out(firm_id, contact.id).await?);
    assert_eq!(fake_wa.sent.lock().unwrap()[0].to_phone, "553177770011");
    Ok(())
}

/// The contact of a new lead gets the number people dial, with the ninth digit.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_new_lead_keeps_the_number_people_dial(app: Application) -> laravel::Result<()> {
    let (firm_id, _) = connected_firm(&app).await?;
    for (from, stored) in [
        ("553177770011", "+5531977770011"),
        ("5531988880022", "+5531988880022"),
        ("553132345678", "+553132345678"),
    ] {
        write(&app, from, "Preciso de ajuda").await;

        let lead = Contact::find_or_fail(last_thread(firm_id).await?.contact_id.expect(from)).await?;
        assert_eq!(lead.phone.as_deref(), Some(stored));
    }
    Ok(())
}

/// Two people with one e-mail, after "É outra pessoa": the messages of the second stay with the second.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_shared_email_does_not_move_the_messages(app: Application) -> laravel::Result<()> {
    let (firm_id, _) = connected_firm(&app).await?;
    let email = Some("familia@example.test".to_string());
    let mut people = Vec::new();
    for phone in ["(31) 97777-0011", "(31) 98888-0022"] {
        let person = create!(Contact::factory() { firm_id, email: email.clone(), phone: Some(phone.to_string()) });
        people.push(person.await?.id);
    }

    write(&app, "5531988880022", "Preciso de ajuda").await;

    let entries = ChannelCaptureEntry::query()
        .filter(ChannelCaptureEntry::firm_id.eq(firm_id))
        .get()
        .await?;
    let found: Vec<_> = entries
        .iter()
        .map(|e| (e.contact_id, e.matched_by.as_deref()))
        .collect();
    assert_eq!(found, [(people[1], Some("contact_id"))]);
    assert_eq!(last_thread(firm_id).await?.contact_id, Some(people[1]));
    Ok(())
}
