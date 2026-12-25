mod index_and_rotation;
mod lifecycle;
mod ninth_digit;

use std::sync::Arc;

use app::config::services::Gemini;
use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{Contact, Firm, PortalAccess, WhatsappConnection, WhatsappThread, WhatsappWebhookEvent};
use app::services::channel_capture::{CaptureChannel, CapturePayload, CaptureSender, MatchedBy, matching};
use app::services::contact_match_keys;
use app::services::portal;
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm, process_pending_for_firm};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient};
use app::support::blind_index::ContactMatchKind;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn setup_whatsapp_connection(firm_id: i64, phone_id: &str) -> laravel::Result<()> {
    create!(WhatsappConnection {
        firm_id,
        waba_id: format!("waba-{phone_id}"),
        phone_number_id: phone_id.to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;
    Ok(())
}

async fn enqueue_whatsapp_text(
    firm_id: i64,
    phone_id: &str,
    wamid: &str,
    from: &str,
    text: &str,
) -> laravel::Result<()> {
    let ts = laravel::now().timestamp();
    let payload = json!({
        "wamid": wamid,
        "from": from,
        "timestamp": ts.as_second(),
        "message_type": "text",
        "body": text,
        "profile_name": null,
    });
    create!(WhatsappWebhookEvent {
        firm_id,
        wamid: wamid.to_string(),
        phone_number_id: phone_id.to_string(),
        phone_hash: Some(phone_hash_for_firm(firm_id, &normalize_whatsapp_phone(from))?),
        event_timestamp: ts,
        payload_encrypted: payload.to_string(),
        status: "queued".to_string(),
        attempts: 0,
    })
    .await?;
    Ok(())
}

async fn seed_portal_access(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    create!(PortalAccess {
        firm_id,
        contact_id,
        status: "ativo".to_string(),
        invited_at: now,
        activated_at: Some(now),
        legal_basis: "lgpd_7_v".to_string(),
    })
    .await?;
    Ok(())
}

async fn set_tax_document(firm_id: i64, contact_id: i64, digits: &str) -> laravel::Result<()> {
    let enc = laravel::crypt::encrypt_string(digits)?;
    db::transaction(async |tx| {
        tx.query("UPDATE contacts SET tax_document_encrypted = $1 WHERE firm_id = $2 AND id = $3")
            .bind(enc)
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
        contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await
    })
    .await
}

async fn deliver_whatsapp_and_load_thread(
    firm_id: i64,
    phone_id: &str,
    wamid: &str,
    from: &str,
) -> laravel::Result<WhatsappThread> {
    setup_whatsapp_connection(firm_id, phone_id).await?;
    enqueue_whatsapp_text(firm_id, phone_id, wamid, from, "Olá").await?;
    let client: Arc<dyn WhatsappClient> = Arc::new(FakeWhatsappClient::new("verify"));
    let gemini = Gemini::default();
    process_pending_for_firm(firm_id, &client, &gemini, None).await?;
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id))
        .first_or_fail()
        .await
}

async fn find_match_once(firm_id: i64, sender: &CaptureSender) -> laravel::Result<Option<matching::MatchOutcome>> {
    db::transaction(async |tx| matching::find_matches(tx, firm_id, sender, false).await).await
}

#[laravel::test]
async fn cross_firm_isolation_across_capture_whatsapp_and_portal(_: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let contact_a = create!(Contact::factory() {
        firm_id: firm_a.id,
        email: Some("shared@example.test".to_string()),
        phone: Some("(11) 98765-4321".to_string()),
    })
    .await?;
    set_tax_document(firm_a.id, contact_a.id, "12345678901").await?;
    seed_portal_access(firm_a.id, contact_a.id).await?;

    let sender = CaptureSender {
        email: Some("shared@example.test".into()),
        phone: Some("11987654321".into()),
        document: Some("123.456.789-01".into()),
        ..Default::default()
    };
    assert!(find_match_once(firm_b.id, &sender).await?.is_none());

    portal::request_login(&firm_b, "shared@example.test", "https://b.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_nothing_sent();
    portal::request_login(&firm_a, "shared@example.test", "https://a.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_sent::<OutboxPlainMail>();

    let thread_b = deliver_whatsapp_and_load_thread(firm_b.id, "pn-iso-b", "wamid.iso.b", "5511987654321").await?;
    assert_ne!(thread_b.contact_id, Some(contact_a.id));
    Ok(())
}

#[laravel::test]
async fn normaliser_equivalence_for_br_phone_and_whatsapp(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let c = create!(Contact::factory() {
        firm_id: firm.id,
        phone: Some("+55 (11) 98888-7777".to_string()),
    })
    .await?;

    let eight = CaptureSender {
        phone: Some("1188887777".into()),
        ..Default::default()
    };
    let hit = find_match_once(firm.id, &eight).await?;
    assert_eq!(hit.map(|m| m.primary_contact_id), Some(c.id));

    let nine = CaptureSender {
        phone: Some("11988887777".into()),
        ..Default::default()
    };
    let hit = find_match_once(firm.id, &nine).await?;
    assert_eq!(
        hit.map(|m| (m.primary_contact_id, m.matched_by)),
        Some((c.id, MatchedBy::Phone))
    );

    let intl = create!(Contact::factory() {
        firm_id: firm.id,
        phone: Some("+1 (415) 555-0199".to_string()),
    })
    .await?;
    let wa = normalize_whatsapp_phone("14155550199");
    let hits = contact_match_keys::lookup_db(firm.id, ContactMatchKind::PhoneWa, &wa).await?;
    assert_eq!(hits, vec![intl.id]);
    Ok(())
}

#[laravel::test]
async fn portal_preserves_ascii_only_email_lowercasing(_: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let firm = create!(Firm::factory() {}).await?;
    let accent = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("á@example.test".to_string()),
    })
    .await?;
    seed_portal_access(firm.id, accent.id).await?;

    portal::request_login(&firm, "Á@example.test", "https://p.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_nothing_sent();
    portal::request_login(&firm, "á@EXAMPLE.TEST", "https://p.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_sent::<OutboxPlainMail>();
    Ok(())
}

#[laravel::test]
async fn ambiguous_matches_flag_capture_and_leave_whatsapp_unlinked(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let c1 = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("dup@example.test".to_string()),
        phone: Some("11977776666".to_string()),
    })
    .await?;
    let c2 = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("dup@example.test".to_string()),
        phone: Some("+55 11 97777-6666".to_string()),
    })
    .await?;

    let sender = CaptureSender {
        email: Some("DUP@example.test".into()),
        email_verified: true,
        ..Default::default()
    };
    let outcome = app::services::channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        sender,
        CapturePayload::default(),
    )
    .await?;
    assert!(outcome.potential_duplicate);
    assert!(outcome.duplicate_candidate_ids.contains(&c1.id));
    assert!(outcome.duplicate_candidate_ids.contains(&c2.id));

    let thread = deliver_whatsapp_and_load_thread(firm.id, "pn-ambig", "wamid.ambig", "5511977776666").await?;
    assert_ne!(thread.contact_id, Some(c1.id));
    assert_ne!(thread.contact_id, Some(c2.id));
    Ok(())
}

#[laravel::test]
async fn portal_request_login_returns_uniform_response(_: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("portal-user@example.test".to_string()),
    })
    .await?;
    seed_portal_access(firm.id, contact.id).await?;

    portal::request_login(&firm, "unknown@example.test", "https://p.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_nothing_sent();
    portal::request_login(&firm, "PORTAL-USER@example.test", "https://p.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_sent::<OutboxPlainMail>();
    Ok(())
}
