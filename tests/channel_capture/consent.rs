use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::{ChannelCaptureEntry, Contact, WhatsappThread};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use app::services::whatsapp::FakeWhatsappClient;
use app::services::whatsapp::retention as wa_retention;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

use super::seed_firm_and_users;

#[laravel::test]
async fn whatsapp_opt_in_and_cross_channel_opt_out_are_honored(_: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users().await?;
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify"));
    let client_dyn: Arc<dyn app::services::whatsapp::WhatsappClient> = fake_wa;

    // Inbound WhatsApp capture does NOT grant business-initiated messaging permission by itself.
    let inbound = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Opt Lead".to_owned()),
            phone: Some("11966665555".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.no-auto-optin".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(inbound.consent_state.whatsapp_messaging, None);

    let now_ts = laravel::now().timestamp();
    let mut thread = create!(WhatsappThread {
        firm_id: firm.id,
        contact_id: Some(inbound.contact_id),
        phone_hash: "hash-opt".to_owned(),
        phone_encrypted: "5511966665555".to_owned(),
        opted_in_at: Some(now_ts),
        window_expires_at: Some(now_ts),
        needs_human_attention: false,
    })
    .await?;

    // Explicit opt-in mirrors to contact_consents
    channel_capture::mirror_whatsapp_opt_in(firm.id, inbound.contact_id, "whatsapp", None).await?;
    let consent = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm.id)
                & ContactConsent::contact_id.eq(inbound.contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(consent.status, "active");

    // Opt-out on WhatsApp mirrors to contact_consents and blocks template sending
    channel_capture::mirror_whatsapp_opt_out(firm.id, inbound.contact_id, "whatsapp", None).await?;
    let revoked = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm.id)
                & ContactConsent::contact_id.eq(inbound.contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(revoked.status, "revoked");

    let send_res =
        wa_retention::send_template_message(firm.id, thread.id, None, "aviso_consulta", "pt_BR", &[], &client_dyn)
            .await;
    assert!(send_res.is_err());
    let _ = &mut thread;

    Ok(())
}

#[laravel::test]
async fn idempotency_and_hourly_cap_are_enforced_atomically(_: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users().await?;

    let first = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Idemp Lead".to_owned()),
            phone: Some("11955554444".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.idemp.1".to_owned()),
            hourly_contact_cap: Some(2),
            ..Default::default()
        },
    )
    .await?;
    assert!(first.created_contact);

    let replay = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Idemp Lead".to_owned()),
            phone: Some("11955554444".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.idemp.1".to_owned()),
            hourly_contact_cap: Some(2),
            ..Default::default()
        },
    )
    .await?;
    assert!(!replay.created_contact);
    assert_eq!(replay.entry_id, first.entry_id);
    assert_eq!(replay.contact_id, first.contact_id);

    // Second capture from same phone succeeds under cap=2
    let second = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Cap Two".to_owned()),
            phone: Some("11955554444".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.cap.2".to_owned()),
            hourly_contact_cap: Some(2),
            ..Default::default()
        },
    )
    .await?;
    assert!(!second.dropped_by_cap);

    // Third capture from same phone in same hour is silently dropped (no 429 oracle)
    let third = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Cap Three".to_owned()),
            phone: Some("11955554444".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.cap.3".to_owned()),
            hourly_contact_cap: Some(2),
            ..Default::default()
        },
    )
    .await?;
    assert!(third.dropped_by_cap);
    assert!(!third.created_contact);
    assert_eq!(third.entry_id, 0);

    // Another IP / sender is NOT blocked by the noisy source
    let other_source = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Clean IP".to_owned()),
            email: Some("clean@example.test".to_owned()),
            ip_address: Some("198.51.100.77".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            hourly_contact_cap: Some(2),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(!other_source.dropped_by_cap);
    assert!(other_source.created_contact);

    // cap <= 0 never allows even the first insert
    let zero_cap = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Zero Cap".to_owned()),
            email: Some("zerocap@example.test".to_owned()),
            ip_address: Some("198.51.100.99".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            hourly_contact_cap: Some(0),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(zero_cap.dropped_by_cap);
    assert!(!zero_cap.created_contact);

    Ok(())
}

#[laravel::test]
async fn unverified_public_submission_never_attaches_or_forges_consent(app: Application) -> laravel::Result<()> {
    let (firm, _, _, _) = seed_firm_and_users().await?;

    let first_resp = app
        .post("/contato")
        .from("/contato")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 10))
        .form([
            ("first_name", "Vitima"),
            ("last_name", "Original"),
            ("email", "vitima@example.test"),
            ("phone", "11999112233"),
            ("message", "Primeira mensagem."),
            ("privacy_acknowledged", "1"),
            ("newsletter", "0"),
            ("service_sensitive_data", "0"),
            ("consent_text_version", "2026-12-04.v1"),
        ])
        .await;
    first_resp.assert_redirect_back_without_errors();

    let victim = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq(Some("vitima@example.test".to_owned())))
        .first_or_fail()
        .await?;

    // Anonymous attacker submits victim's email with opt-in consents
    let second_resp = app
        .post("/contato")
        .from("/contato")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 11))
        .form([
            ("first_name", "Atacante"),
            ("last_name", "Anonimo"),
            ("email", "vitima@example.test"),
            ("phone", "11900001111"),
            ("message", "Tentativa de anexo."),
            ("privacy_acknowledged", "1"),
            ("newsletter", "1"),
            ("service_sensitive_data", "1"),
            ("consent_text_version", "2026-12-04.v1"),
        ])
        .await;
    second_resp.assert_redirect_back_without_errors();
    assert_eq!(first_resp.status(), second_resp.status());
    assert_eq!(first_resp.session("status"), second_resp.session("status"));

    // Victim's interactions and consents are completely untouched
    let victim_interactions =
        query!("SELECT count(*) FROM contact_interactions WHERE firm_id = {firm.id} AND contact_id = {victim.id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(victim_interactions, Some(0));
    let victim_consents =
        query!("SELECT count(*) FROM contact_consents WHERE firm_id = {firm.id} AND contact_id = {victim.id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(victim_consents, Some(0));

    // A separate flagged contact was created with potential_duplicate = true pointing to victim
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq(Some("vitima@example.test".to_owned())))
        .order_by(Contact::id.asc())
        .get()
        .await?;
    assert_eq!(contacts.len(), 2);
    let flagged_entry = ChannelCaptureEntry::query()
        .filter(ChannelCaptureEntry::firm_id.eq(firm.id) & ChannelCaptureEntry::contact_id.eq(contacts[1].id))
        .first_or_fail()
        .await?;
    assert!(flagged_entry.potential_duplicate);
    assert_eq!(flagged_entry.duplicate_candidate_ids, json!([victim.id]));

    Ok(())
}
