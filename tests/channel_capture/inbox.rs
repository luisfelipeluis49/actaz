use app::models::{ChannelCaptureEntry, Firm, LegalCase};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use app::services::contact_intake::ConsentChoices;
use app::services::crm_retention;
use laravel::crypt;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::seed_firm_and_users;

#[laravel::test]
async fn merge_with_interaction_id_and_interaction_deletion_preserve_capture_entries(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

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
    let (firm, admin, supervised, _) = seed_firm_and_users().await?;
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
