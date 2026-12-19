use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::{ChannelCaptureEntry, Contact, Firm, WhatsappThread};
use app::services::channel_capture::{self, CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender};
use app::services::whatsapp::FakeWhatsappClient;
use app::services::whatsapp::retention as wa_retention;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

use super::seed_firm_and_users;

/// A WhatsApp lead that is captured without any messaging consent.
async fn capture_unconsented_whatsapp_lead(firm_id: i64) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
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
    .await
}

/// An opted-in WhatsApp thread for `contact_id`, returning its id.
async fn create_opted_in_thread(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    let now_ts = laravel::now().timestamp();
    let thread = create!(WhatsappThread {
        firm_id: firm_id,
        contact_id: Some(contact_id),
        phone_hash: "hash-opt".to_owned(),
        phone_encrypted: "5511966665555".to_owned(),
        opted_in_at: Some(now_ts),
        window_expires_at: Some(now_ts),
        needs_human_attention: false,
    })
    .await?;
    Ok(thread.id)
}

/// The most recent WhatsApp messaging consent row of the contact.
async fn latest_whatsapp_consent(firm_id: i64, contact_id: i64) -> laravel::Result<ContactConsent> {
    ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first_or_fail()
        .await
}

#[laravel::test]
async fn whatsapp_opt_in_and_cross_channel_opt_out_are_honored(_: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users().await?;
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify"));
    let client_dyn: Arc<dyn app::services::whatsapp::WhatsappClient> = fake_wa;

    // Inbound WhatsApp capture does NOT grant business-initiated messaging permission by itself.
    let inbound = capture_unconsented_whatsapp_lead(firm.id).await?;
    assert_eq!(inbound.consent_state.whatsapp_messaging, None);
    let thread_id = create_opted_in_thread(firm.id, inbound.contact_id).await?;

    // Explicit opt-in mirrors to contact_consents
    channel_capture::mirror_whatsapp_opt_in(firm.id, inbound.contact_id, "whatsapp", None).await?;
    let consent = latest_whatsapp_consent(firm.id, inbound.contact_id).await?;
    assert_eq!(consent.status, "active");

    // Opt-out on WhatsApp mirrors to contact_consents and blocks template sending
    channel_capture::mirror_whatsapp_opt_out(firm.id, inbound.contact_id, "whatsapp", None).await?;
    let revoked = latest_whatsapp_consent(firm.id, inbound.contact_id).await?;
    assert_eq!(revoked.status, "revoked");

    let send_res =
        wa_retention::send_template_message(firm.id, thread_id, None, "aviso_consulta", "pt_BR", &[], &client_dyn)
            .await;
    assert!(send_res.is_err());

    Ok(())
}

/// A verified-or-not WhatsApp capture from the shared idempotency test phone.
async fn capture_idemp_whatsapp(
    firm_id: i64,
    name: &str,
    phone_verified: bool,
    external_id: &str,
) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some(name.to_owned()),
            phone: Some("11955554444".to_owned()),
            phone_verified,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some(external_id.to_owned()),
            hourly_contact_cap: Some(2),
            ..Default::default()
        },
    )
    .await
}

/// A website-form capture from `ip` with the given hourly contact cap.
async fn capture_web_form(
    firm_id: i64,
    name: &str,
    email: &str,
    ip: &str,
    cap: i32,
) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some(name.to_owned()),
            email: Some(email.to_owned()),
            ip_address: Some(ip.to_owned()),
            ..Default::default()
        },
        CapturePayload {
            hourly_contact_cap: Some(cap),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await
}

/// Replaying the same external message returns the original entry and contact.
async fn assert_replay_matches_first(firm_id: i64, first: &CaptureOutcome) -> laravel::Result<()> {
    let replay = capture_idemp_whatsapp(firm_id, "Idemp Lead", false, "wamid.idemp.1").await?;
    assert!(!replay.created_contact);
    assert_eq!(replay.entry_id, first.entry_id);
    assert_eq!(replay.contact_id, first.contact_id);
    Ok(())
}

/// Third capture from the same phone in the same hour is silently dropped (no 429 oracle).
async fn assert_third_capture_dropped(firm_id: i64) -> laravel::Result<()> {
    let third = capture_idemp_whatsapp(firm_id, "Cap Three", true, "wamid.cap.3").await?;
    assert!(third.dropped_by_cap);
    assert!(!third.created_contact);
    assert_eq!(third.entry_id, 0);
    Ok(())
}

#[laravel::test]
async fn idempotency_and_hourly_cap_are_enforced_atomically(_: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users().await?;

    let first = capture_idemp_whatsapp(firm.id, "Idemp Lead", false, "wamid.idemp.1").await?;
    assert!(first.created_contact);
    assert_replay_matches_first(firm.id, &first).await?;

    // Second capture from same phone succeeds under cap=2
    let second = capture_idemp_whatsapp(firm.id, "Cap Two", true, "wamid.cap.2").await?;
    assert!(!second.dropped_by_cap);

    assert_third_capture_dropped(firm.id).await?;

    // Another IP / sender is NOT blocked by the noisy source
    let other_source = capture_web_form(firm.id, "Clean IP", "clean@example.test", "198.51.100.77", 2).await?;
    assert!(!other_source.dropped_by_cap);
    assert!(other_source.created_contact);

    // cap <= 0 never allows even the first insert
    let zero_cap = capture_web_form(firm.id, "Zero Cap", "zerocap@example.test", "198.51.100.99", 0).await?;
    assert!(zero_cap.dropped_by_cap);
    assert!(!zero_cap.created_contact);

    Ok(())
}

/// Posts the public contact form from `ip` with the given fields.
async fn submit_contact_form(app: &Application, ip: std::net::Ipv4Addr, fields: [(&str, &str); 9]) -> TestResponse {
    app.post("/contato").from("/contato").with_ip(ip).form(fields).await
}

/// The victim's interactions and consents are untouched by the attacker's submission.
async fn assert_victim_untouched(firm: &Firm, victim: &Contact) -> laravel::Result<()> {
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
    Ok(())
}

/// The attacker's submission lands as a separate contact flagged as a potential duplicate of the victim.
async fn assert_flagged_duplicate(firm: &Firm, victim: &Contact) -> laravel::Result<()> {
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

/// An anonymous attacker resubmits the victim's e-mail with opt-in consents; the reply must match the first.
async fn assert_attacker_resubmission_is_indistinguishable(app: &Application, first_resp: &TestResponse) {
    // Anonymous attacker submits victim's email with opt-in consents
    let second_resp = submit_contact_form(
        app,
        std::net::Ipv4Addr::new(192, 0, 2, 11),
        [
            ("first_name", "Atacante"),
            ("last_name", "Anonimo"),
            ("email", "vitima@example.test"),
            ("phone", "11900001111"),
            ("message", "Tentativa de anexo."),
            ("privacy_acknowledged", "1"),
            ("newsletter", "1"),
            ("service_sensitive_data", "1"),
            ("consent_text_version", "2026-12-04.v1"),
        ],
    )
    .await;
    second_resp.assert_redirect_back_without_errors();
    assert_eq!(first_resp.status(), second_resp.status());
    assert_eq!(first_resp.session("status"), second_resp.session("status"));
}

#[laravel::test]
async fn unverified_public_submission_never_attaches_or_forges_consent(app: Application) -> laravel::Result<()> {
    let (firm, _, _, _) = seed_firm_and_users().await?;

    let first_resp = submit_contact_form(
        &app,
        std::net::Ipv4Addr::new(192, 0, 2, 10),
        [
            ("first_name", "Vitima"),
            ("last_name", "Original"),
            ("email", "vitima@example.test"),
            ("phone", "11999112233"),
            ("message", "Primeira mensagem."),
            ("privacy_acknowledged", "1"),
            ("newsletter", "0"),
            ("service_sensitive_data", "0"),
            ("consent_text_version", "2026-12-04.v1"),
        ],
    )
    .await;
    first_resp.assert_redirect_back_without_errors();

    let victim = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq(Some("vitima@example.test".to_owned())))
        .first_or_fail()
        .await?;

    // Anonymous attacker submits victim's email with opt-in consents
    assert_attacker_resubmission_is_indistinguishable(&app, &first_resp).await;

    assert_victim_untouched(&firm, &victim).await?;
    assert_flagged_duplicate(&firm, &victim).await?;

    Ok(())
}
