use app::models::{ChannelCaptureEntry, Contact};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender, MatchedBy};
use app::services::crm_reports::{self, RawFilters};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::seed_firm_and_users;

#[laravel::test]
async fn captures_all_five_channels_and_reports_per_channel(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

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
async fn matches_by_email_phone_document_and_never_by_name_alone(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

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
async fn ambiguous_match_flags_potential_duplicate_without_auto_merge(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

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
