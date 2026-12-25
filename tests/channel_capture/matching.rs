use app::models::{ChannelCaptureEntry, Contact};
use app::services::channel_capture::{self, CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender, MatchedBy};
use app::services::crm_reports::{self, RawFilters};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::seed_firm_and_users;

async fn capture_staff_manual_lead(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    let manual = channel_capture::capture(
        firm_id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Manual Lead".to_owned()),
            email: Some("manual@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("staff_triage".to_owned()),
            actor_user_id: Some(admin_id),
            ..Default::default()
        },
    )
    .await?;
    assert!(manual.created_contact);
    Ok(())
}

async fn capture_website_form_lead(firm_id: i64) -> laravel::Result<()> {
    let web_form = channel_capture::capture(
        firm_id,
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
    Ok(())
}

async fn capture_chatbot_lead(firm_id: i64) -> laravel::Result<()> {
    let chatbot = channel_capture::capture(
        firm_id,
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
    Ok(())
}

async fn capture_whatsapp_lead(firm_id: i64) -> laravel::Result<()> {
    let wa = channel_capture::capture(
        firm_id,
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
    Ok(())
}

async fn capture_portal_request(firm_id: i64) -> laravel::Result<()> {
    let portal_client = create!(Contact {
        firm_id,
        contact_type: "client",
        is_company: false,
        status: "converted",
        source: "client_portal",
        name: "Portal Client".to_owned(),
        email: Some("portal@example.test".to_owned()),
    })
    .await?;
    let portal = channel_capture::capture(
        firm_id,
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
    Ok(())
}

async fn assert_channels_reported(firm_id: i64) -> laravel::Result<()> {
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
    let summary = crm_reports::summary(firm_id, &filters).await?;
    let channels: Vec<_> = summary.by_channel.iter().filter_map(|r| r.channel.as_deref()).collect();
    assert!(channels.contains(&"manual"));
    assert!(channels.contains(&"website_form"));
    assert!(channels.contains(&"website_chatbot"));
    assert!(channels.contains(&"whatsapp"));
    Ok(())
}

#[laravel::test]
async fn captures_all_five_channels_and_reports_per_channel(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

    capture_staff_manual_lead(firm.id, admin.id).await?;
    capture_website_form_lead(firm.id).await?;
    capture_chatbot_lead(firm.id).await?;
    capture_whatsapp_lead(firm.id).await?;
    capture_portal_request(firm.id).await?;
    assert_channels_reported(firm.id).await?;

    Ok(())
}

async fn seed_maria_contact(firm_id: i64) -> laravel::Result<i64> {
    let first = channel_capture::capture(
        firm_id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Maria Silva".to_owned()),
            email: Some("maria@example.test".to_owned()),
            email_verified: true,
            phone: Some("11977776666".to_owned()),
            document: Some("529.982.247-25".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(first.created_contact);
    Ok(first.contact_id)
}

fn assert_existing_match(outcome: &CaptureOutcome, contact_id: i64, matched_by: MatchedBy) {
    assert!(!outcome.created_contact);
    assert_eq!(outcome.contact_id, contact_id);
    assert_eq!(outcome.matched_by, Some(matched_by));
}

async fn assert_same_name_does_not_match(firm_id: i64, existing_contact_id: i64) -> laravel::Result<()> {
    // Same name only -> must NOT match!
    let name_only = channel_capture::capture(
        firm_id,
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
    assert_ne!(name_only.contact_id, existing_contact_id);
    Ok(())
}

async fn assert_matches_by_document(firm_id: i64, admin_id: i64, contact_id: i64) -> laravel::Result<()> {
    // Match by document (CPF) via verified staff entry
    let by_doc = channel_capture::capture(
        firm_id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Outra Pessoa".to_owned()),
            document: Some("52998224725".to_owned()),
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(admin_id),
            ..Default::default()
        },
    )
    .await?;
    assert_existing_match(&by_doc, contact_id, MatchedBy::Document);
    Ok(())
}

async fn assert_matches_by_phone(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    // Match by normalized phone (verified WhatsApp sender)
    let by_phone = channel_capture::capture(
        firm_id,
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
    assert_existing_match(&by_phone, contact_id, MatchedBy::Phone);
    Ok(())
}

async fn assert_matches_by_email(firm_id: i64, admin_id: i64, contact_id: i64) -> laravel::Result<()> {
    // Match by verified email (staff manual entry)
    let by_email = channel_capture::capture(
        firm_id,
        CaptureChannel::Manual,
        CaptureSender {
            email: Some("MARIA@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(admin_id),
            ..Default::default()
        },
    )
    .await?;
    assert_existing_match(&by_email, contact_id, MatchedBy::Email);
    Ok(())
}

#[laravel::test]
async fn matches_by_email_phone_document_and_never_by_name_alone(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

    let contact_id = seed_maria_contact(firm.id).await?;
    assert_same_name_does_not_match(firm.id, contact_id).await?;
    assert_matches_by_document(firm.id, admin.id, contact_id).await?;
    assert_matches_by_phone(firm.id, contact_id).await?;
    assert_matches_by_email(firm.id, admin.id, contact_id).await?;

    Ok(())
}

async fn seed_duplicate_contacts(firm_id: i64) -> laravel::Result<(Contact, Contact)> {
    let c1 = create!(Contact {
        firm_id,
        contact_type: "lead",
        is_company: false,
        status: "new",
        source: "manual",
        name: "Duplicado Um".to_owned(),
        email: Some("dup@example.test".to_owned()),
    })
    .await?;
    let c2 = create!(Contact {
        firm_id,
        contact_type: "lead",
        is_company: false,
        status: "new",
        source: "manual",
        name: "Duplicado Dois".to_owned(),
        email: Some("dup@example.test".to_owned()),
    })
    .await?;
    Ok((c1, c2))
}

#[laravel::test]
async fn ambiguous_match_flags_potential_duplicate_without_auto_merge(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;
    let (c1, c2) = seed_duplicate_contacts(firm.id).await?;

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
