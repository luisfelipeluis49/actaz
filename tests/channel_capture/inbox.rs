use app::models::{ChannelCaptureEntry, Firm, User};
use app::services::channel_capture::{self, CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender};
use app::services::crm_retention;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::seed_firm_and_users;

/// A verified WhatsApp message from the origin phone, optionally carrying a description.
async fn capture_origin_message(
    firm_id: i64,
    external_id: &str,
    description: Option<&str>,
) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some("Origem WA".to_owned()),
            phone: Some("11944443333".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            external_id: Some(external_id.to_owned()),
            description: description.map(str::to_owned),
            ..Default::default()
        },
    )
    .await
}

/// The manual contact that the merged capture is moved into.
async fn capture_destination(firm_id: i64, actor_id: i64) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some("Destino".to_owned()),
            email: Some("destino@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            actor_user_id: Some(actor_id),
            ..Default::default()
        },
    )
    .await
}

/// Deletes the interaction, as an erasure would, so the capture entry must keep its firm and contact.
async fn erase_interaction(firm_id: i64, interaction_id: i64) -> laravel::Result<()> {
    laravel::db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.crm_erasure = 'on'").statement().await?;
        tx.query("DELETE FROM contact_interactions WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(interaction_id)
            .delete()
            .await?;
        Ok(())
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn merge_with_interaction_id_and_interaction_deletion_preserve_capture_entries(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seed_firm_and_users().await?;

    let source = capture_origin_message(firm.id, "wamid.merge.1", None).await?;

    // Second verified WhatsApp message creates a non-null interaction_id on the capture entry
    let source_interaction = capture_origin_message(firm.id, "wamid.merge.2", Some("Segunda mensagem")).await?;
    let interaction_id = source_interaction.interaction_id.expect("expected interaction_id");

    let target = capture_destination(firm.id, admin.id).await?;

    // Merging source (which has a capture entry with non-null interaction_id) into target succeeds
    app::services::contact_merge::merge(&admin, firm.id, source.contact_id, target.contact_id).await?;
    let moved_entry = ChannelCaptureEntry::find_or_fail(source_interaction.entry_id).await?;
    assert_eq!(moved_entry.firm_id, firm.id);
    assert_eq!(moved_entry.contact_id, target.contact_id);
    assert_eq!(moved_entry.interaction_id, Some(interaction_id));

    erase_interaction(firm.id, interaction_id).await?;

    let after_delete = ChannelCaptureEntry::find_or_fail(source_interaction.entry_id).await?;
    assert_eq!(after_delete.firm_id, firm.id);
    assert_eq!(after_delete.contact_id, target.contact_id);
    assert_eq!(after_delete.interaction_id, None);

    Ok(())
}

/// A website-form lead with a verified e-mail, captured with the given payload.
async fn capture_inbox_lead(firm_id: i64, name: &str, payload: CapturePayload) -> laravel::Result<CaptureOutcome> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some(name.to_owned()),
            email: Some("inbox@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        payload,
    )
    .await
}

/// A supervised lawyer can open the inbox but cannot change an entry's status.
async fn assert_supervised_permissions(app: &Application, supervised: &User, entry_id: i64) {
    // SupervisedLawyer can view inbox (crm.contacts.view)
    app.get("/erp/crm/captura")
        .acting_as(supervised)
        .await
        .assert_status(200);

    // SupervisedLawyer lacks crm.contacts.manage -> 403 on assign/status
    app.post(format!("/erp/crm/captura/{entry_id}/status"))
        .acting_as(supervised)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(403);
}

/// An entry of another firm is invisible to this firm's admin.
async fn assert_cross_firm_entry_hidden(app: &Application, admin: &User, entry_id: i64) {
    // Cross-firm entry -> 404
    app.post(format!("/erp/crm/captura/{entry_id}/status"))
        .acting_as(admin)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(404);
}

/// Assigns the entry, then checks the revision guard before and after a valid status change.
async fn assign_then_handle_with_revision_guard(app: &Application, admin: &User, entry_id: i64) {
    // Valid assign + status update by admin
    app.post(format!("/erp/crm/captura/{entry_id}/atribuir"))
        .acting_as(admin)
        .json(json!({ "assigned_user_id": admin.id, "expected_revision": 1 }))
        .await
        .assert_redirect();

    // Stale revision -> 409
    app.post(format!("/erp/crm/captura/{entry_id}/status"))
        .acting_as(admin)
        .json(json!({ "status": "handled", "expected_revision": 1 }))
        .await
        .assert_status(409);

    // Current revision (2) -> succeeds
    app.post(format!("/erp/crm/captura/{entry_id}/status"))
        .acting_as(admin)
        .json(json!({ "status": "handled", "expected_revision": 2 }))
        .await
        .assert_redirect();
}

#[laravel::test]
async fn inbox_permissions_cross_firm_isolation_and_revision_guard(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = seed_firm_and_users().await?;
    let other_firm = create!(Firm::factory() {}).await?;

    let captured = capture_inbox_lead(
        firm.id,
        "Inbox Lead",
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            privacy_acknowledged: true,
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;

    let other_captured = capture_inbox_lead(
        other_firm.id,
        "Other Firm Lead",
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_ne!(captured.contact_id, other_captured.contact_id);

    assert_supervised_permissions(&app, &supervised, captured.entry_id).await;
    assert_cross_firm_entry_hidden(&app, &admin, other_captured.entry_id).await;
    assign_then_handle_with_revision_guard(&app, &admin, captured.entry_id).await;

    assert_entry_handled_by(captured.entry_id, admin.id).await?;
    assert_export_and_erasure(firm.id, captured.contact_id, captured.entry_id, admin.id).await?;

    Ok(())
}

/// The entry ended up handled by `admin_id` at revision 3.
async fn assert_entry_handled_by(entry_id: i64, admin_id: i64) -> laravel::Result<()> {
    let updated = ChannelCaptureEntry::find_or_fail(entry_id).await?;
    assert_eq!(updated.status, "handled");
    assert_eq!(updated.handled_by_user_id, Some(admin_id));
    assert_eq!(updated.revision, 3);
    Ok(())
}

/// The contact's capture is exported, then erased together with its entry.
async fn assert_export_and_erasure(firm_id: i64, contact_id: i64, entry_id: i64, admin_id: i64) -> laravel::Result<()> {
    // Export and erasure coverage
    let exported = channel_capture::export_for_contact(firm_id, contact_id).await?;
    assert_eq!(exported.len(), 1);
    let _ = crm_retention::request_erasure(firm_id, contact_id, admin_id).await?;
    assert!(ChannelCaptureEntry::find(entry_id).await?.is_none());
    Ok(())
}
