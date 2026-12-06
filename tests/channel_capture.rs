use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::{ChannelCaptureEntry, Contact, Firm, LegalCase, User, WhatsappThread};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender, MatchedBy};
use app::services::contact_intake::ConsentChoices;
use app::services::crm_reports::{self, RawFilters};
use app::services::crm_retention;
use app::services::whatsapp::FakeWhatsappClient;
use app::services::whatsapp::retention as wa_retention;
use laravel::crypt;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

async fn seed_firm_and_users(app: &Application) -> laravel::Result<(Firm, User, User, User)> {
    app.seed(app::seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let autonomous = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    Ok((firm, admin, supervised, autonomous))
}

#[laravel::test]
async fn captures_all_five_channels_and_reports_per_channel(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users(&app).await?;

    let manual = channel_capture::capture(
        firm.id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Manual Lead".to_owned()),
            email: Some("manual@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("staff_triage".to_owned()),
            actor_user_id: Some(admin.id),
            ..Default::default()
        },
    )
    .await?;
    assert!(manual.created_contact);

    let web_form = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Form Lead".to_owned()),
            email: Some("form@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(web_form.created_contact);

    let chatbot = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteChatbot,
        CaptureSender {
            name: Some("Chatbot Lead".to_owned()),
            email: Some("chatbot@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("chatbot_lead".to_owned()),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(chatbot.created_contact);

    let wa = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("WhatsApp Lead".to_owned()),
            phone: Some("11988887777".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("whatsapp_thread:1".to_owned()),
            external_id: Some("wamid.ch5".to_owned()),
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(wa.created_contact);

    let portal_client = create!(Contact {
        firm_id: firm.id,
        contact_type: "client",
        is_company: false,
        status: "converted",
        source: "client_portal",
        name: "Portal Client".to_owned(),
        email: Some("portal@example.test".to_owned()),
    })
    .await?;
    let portal = channel_capture::capture(
        firm.id,
        CaptureChannel::ClientPortal,
        CaptureSender {
            contact_id: Some(portal_client.id),
            name: Some(portal_client.name.clone()),
            email: portal_client.email.clone(),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("portal_request:99".to_owned()),
            external_id: Some("portal_upload:99:1".to_owned()),
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(!portal.created_contact);
    assert_eq!(portal.matched_by, Some(MatchedBy::ContactId));
    assert!(portal.interaction_id.is_some());

    let current = crm_reports::current_month()?;
    let filters = crm_reports::parse_filters(
        &RawFilters {
            de: None,
            ate: None,
            area: None,
            canal: None,
        },
        current,
    )
    .unwrap();
    let summary = crm_reports::summary(firm.id, &filters).await?;
    let channels: Vec<_> = summary.by_channel.iter().filter_map(|r| r.channel.as_deref()).collect();
    assert!(channels.contains(&"manual"));
    assert!(channels.contains(&"website_form"));
    assert!(channels.contains(&"website_chatbot"));
    assert!(channels.contains(&"whatsapp"));

    Ok(())
}

#[laravel::test]
async fn matches_by_email_phone_document_and_never_by_name_alone(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users(&app).await?;

    let first = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Maria Silva".to_owned()),
            email: Some("maria@example.test".to_owned()),
            email_verified: true,
            phone: Some("11977776666".to_owned()),
            document: Some("123.456.789-01".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(first.created_contact);

    // Same name only -> must NOT match!
    let name_only = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Maria Silva".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(name_only.created_contact);
    assert_ne!(name_only.contact_id, first.contact_id);

    // Match by document (CPF) via verified staff entry
    let by_doc = channel_capture::capture(
        firm.id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Outra Pessoa".to_owned()),
            document: Some("12345678901".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(admin.id),
            ..Default::default()
        },
    )
    .await?;
    assert!(!by_doc.created_contact);
    assert_eq!(by_doc.contact_id, first.contact_id);
    assert_eq!(by_doc.matched_by, Some(MatchedBy::Document));

    // Match by normalized phone (verified WhatsApp sender)
    let by_phone = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            phone: Some("+55 (11) 97777-6666".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.phone".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert!(!by_phone.created_contact);
    assert_eq!(by_phone.contact_id, first.contact_id);
    assert_eq!(by_phone.matched_by, Some(MatchedBy::Phone));

    // Match by verified email (staff manual entry)
    let by_email = channel_capture::capture(
        firm.id,
        CaptureChannel::Manual,
        CaptureSender {
            email: Some("MARIA@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(admin.id),
            ..Default::default()
        },
    )
    .await?;
    assert!(!by_email.created_contact);
    assert_eq!(by_email.contact_id, first.contact_id);
    assert_eq!(by_email.matched_by, Some(MatchedBy::Email));

    Ok(())
}

#[laravel::test]
async fn ambiguous_match_flags_potential_duplicate_without_auto_merge(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users(&app).await?;

    let c1 = create!(Contact {
        firm_id: firm.id,
        contact_type: "lead",
        is_company: false,
        status: "new",
        source: "manual",
        name: "Duplicado Um".to_owned(),
        email: Some("dup@example.test".to_owned()),
    })
    .await?;
    let c2 = create!(Contact {
        firm_id: firm.id,
        contact_type: "lead",
        is_company: false,
        status: "new",
        source: "manual",
        name: "Duplicado Dois".to_owned(),
        email: Some("dup@example.test".to_owned()),
    })
    .await?;

    let outcome = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            email: Some("dup@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.ambig".to_owned()),
            ..Default::default()
        },
    )
    .await?;

    assert!(!outcome.created_contact);
    assert!(outcome.potential_duplicate);
    assert_eq!(outcome.duplicate_candidate_ids.len(), 2);
    assert!(outcome.duplicate_candidate_ids.contains(&c1.id));
    assert!(outcome.duplicate_candidate_ids.contains(&c2.id));

    // Both contacts still exist (no auto-merge).
    assert!(Contact::find(c1.id).await?.is_some());
    assert!(Contact::find(c2.id).await?.is_some());

    // Staff merge clears potential_duplicate.
    app::services::contact_merge::merge(&admin, firm.id, c1.id, c2.id).await?;
    let entry = ChannelCaptureEntry::find_or_fail(outcome.entry_id).await?;
    assert!(!entry.potential_duplicate);
    assert_eq!(entry.contact_id, c2.id);

    Ok(())
}

#[laravel::test]
async fn whatsapp_opt_in_and_cross_channel_opt_out_are_honored(app: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users(&app).await?;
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
async fn idempotency_and_hourly_cap_are_enforced_atomically(app: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _) = seed_firm_and_users(&app).await?;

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
    let (firm, _, _, _) = seed_firm_and_users(&app).await?;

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

#[laravel::test]
async fn merge_with_interaction_id_and_interaction_deletion_preserve_capture_entries(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users(&app).await?;

    let source = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Origem WA".to_owned()),
            phone: Some("11944443333".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.merge.1".to_owned()),
            ..Default::default()
        },
    )
    .await?;

    // Second verified WhatsApp message creates a non-null interaction_id on the capture entry
    let source_interaction = channel_capture::capture(
        firm.id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Origem WA".to_owned()),
            phone: Some("11944443333".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some("wamid.merge.2".to_owned()),
            description: Some("Segunda mensagem".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    let interaction_id = source_interaction.interaction_id.expect("expected interaction_id");

    let target = channel_capture::capture(
        firm.id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Destino".to_owned()),
            email: Some("destino@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(admin.id),
            ..Default::default()
        },
    )
    .await?;

    // Merging source (which has a capture entry with non-null interaction_id) into target succeeds
    app::services::contact_merge::merge(&admin, firm.id, source.contact_id, target.contact_id).await?;
    let moved_entry = ChannelCaptureEntry::find_or_fail(source_interaction.entry_id).await?;
    assert_eq!(moved_entry.firm_id, firm.id);
    assert_eq!(moved_entry.contact_id, target.contact_id);
    assert_eq!(moved_entry.interaction_id, Some(interaction_id));

    // Deleting the interaction sets interaction_id = NULL while preserving firm_id and contact_id
    laravel::db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.crm_erasure = 'on'").statement().await?;
        tx.query("DELETE FROM contact_interactions WHERE firm_id = $1 AND id = $2")
            .bind(firm.id)
            .bind(interaction_id)
            .delete()
            .await?;
        Ok(())
    })
    .await?;

    let after_delete = ChannelCaptureEntry::find_or_fail(source_interaction.entry_id).await?;
    assert_eq!(after_delete.firm_id, firm.id);
    assert_eq!(after_delete.contact_id, target.contact_id);
    assert_eq!(after_delete.interaction_id, None);

    Ok(())
}

#[laravel::test]
async fn inbox_permissions_cross_firm_isolation_and_revision_guard(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = seed_firm_and_users(&app).await?;
    let other_firm = create!(Firm::factory() {}).await?;

    let captured = channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Inbox Lead".to_owned()),
            email: Some("inbox@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            privacy_acknowledged: true,
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;

    let other_captured = channel_capture::capture(
        other_firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Other Firm Lead".to_owned()),
            email: Some("inbox@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_ne!(captured.contact_id, other_captured.contact_id);

    // SupervisedLawyer can view inbox (crm.contacts.view)
    app.get("/erp/crm/captura")
        .acting_as(&supervised)
        .await
        .assert_status(200);

    // SupervisedLawyer lacks crm.contacts.manage -> 403 on assign/status
    app.post(format!("/erp/crm/captura/{}/status", captured.entry_id))
        .acting_as(&supervised)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(403);

    // Cross-firm entry -> 404
    app.post(format!("/erp/crm/captura/{}/status", other_captured.entry_id))
        .acting_as(&admin)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(404);

    // Valid assign + status update by admin
    app.post(format!("/erp/crm/captura/{}/atribuir", captured.entry_id))
        .acting_as(&admin)
        .json(json!({ "assigned_user_id": admin.id, "expected_revision": 1 }))
        .await
        .assert_redirect();

    // Stale revision -> 409
    app.post(format!("/erp/crm/captura/{}/status", captured.entry_id))
        .acting_as(&admin)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(409);

    // Current revision (2) -> succeeds
    app.post(format!("/erp/crm/captura/{}/status", captured.entry_id))
        .acting_as(&admin)
        .json(json!({ "status": "handled", "expected_revision": 2 }))
        .await
        .assert_redirect();

    let updated = ChannelCaptureEntry::find_or_fail(captured.entry_id).await?;
    assert_eq!(updated.status, "handled");
    assert_eq!(updated.handled_by_user_id, Some(admin.id));
    assert_eq!(updated.revision, 3);

    // Export and erasure coverage
    let exported = channel_capture::export_for_contact(firm.id, captured.contact_id).await?;
    assert_eq!(exported.len(), 1);
    let _ = crm_retention::request_erasure(firm.id, captured.contact_id, admin.id).await?;
    assert!(ChannelCaptureEntry::find(captured.entry_id).await?.is_none());

    let _ = (
        ConsentChoices {
            sensitive_data: false,
            newsletter: false,
            text_version: None,
        },
        LegalCase::query(),
        crypt::encrypt_string("x"),
        query!("SELECT 1"),
    );

    Ok(())
}
