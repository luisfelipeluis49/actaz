use app::models::{
    ActivityLog, ConfidentialAccessLog, Firm, LEVEL_CONFIDENCIAL, User, VaultDocument, WhatsappMessage, WhatsappThread,
};
use app::services::channel_capture;
use app::services::vault::{self, NewDocument};
use app::services::whatsapp::retention;
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{app_with_whatsapp, seed_client, seed_user_with_permission};

async fn seed_linked_thread(firm_id: i64, contact_id: i64, phone: &str) -> laravel::Result<WhatsappThread> {
    let norm = normalize_whatsapp_phone(phone);
    create!(WhatsappThread {
        firm_id: firm_id,
        contact_id: Some(contact_id),
        phone_hash: phone_hash_for_firm(firm_id, &norm)?,
        phone_encrypted: norm,
        needs_human_attention: false,
    })
    .await
}

#[laravel::test(app = app_with_whatsapp)]
async fn multi_thread_regrant_clears_all_threads_persists_evidence_and_inertia_errors(
    app: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let staff = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    let contact = seed_client(firm.id, "Joao Multithread", "11988884001").await?;
    let thread_1 = seed_linked_thread(firm.id, contact.id, "5511988884001").await?;
    let thread_2 = seed_linked_thread(firm.id, contact.id, "5511988884002").await?;

    channel_capture::mirror_whatsapp_opt_out(firm.id, contact.id, "whatsapp", None).await?;
    let mut t2 = WhatsappThread::find_or_fail(thread_2.id).await?;
    update!(t2 {
        opted_out_at: None::<laravel::time::Timestamp>
    })
    .await?;

    let page = app
        .get(format!("/erp/crm/whatsapp/{}", thread_2.id))
        .acting_as(&staff)
        .await;
    let inertia = page.assert_ok().assert_inertia();
    assert_eq!(inertia.page().props["active_thread"]["opted_out"], json!(true));

    assert_inertia_validation_redirect(&app, &staff, thread_2.id).await;

    let evidence = "Cliente confirmou novo opt-in por e-mail em 19/12/2026";
    app.post(format!("/erp/crm/whatsapp/{}/opt-in", thread_2.id))
        .acting_as(&staff)
        .json(json!({ "regrant": true, "evidence": evidence }))
        .await
        .assert_redirect();

    assert_both_threads_regranted_and_evidence_logged(firm.id, thread_1.id, thread_2.id, evidence).await
}

async fn assert_inertia_validation_redirect(app: &Application, staff: &User, thread_id: i64) {
    let opt_in_body = serde_json::to_vec(&json!({ "regrant": false })).unwrap();
    app.post(format!("/erp/crm/whatsapp/{thread_id}/opt-in"))
        .acting_as(staff)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .header("accept", "text/html, application/xhtml+xml")
        .header("content-type", "application/json")
        .body(opt_in_body)
        .await
        .assert_redirect();

    let tpl_body = serde_json::to_vec(
        &json!({ "template_name": "aviso_consulta", "language_code": "pt_BR", "params": ["20/12"] }),
    )
    .unwrap();
    app.post(format!("/erp/crm/whatsapp/{thread_id}/template"))
        .acting_as(staff)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .header("accept", "text/html, application/xhtml+xml")
        .header("content-type", "application/json")
        .body(tpl_body)
        .await
        .assert_redirect();
}

async fn assert_both_threads_regranted_and_evidence_logged(
    firm_id: i64,
    thread_1_id: i64,
    thread_2_id: i64,
    evidence: &str,
) -> laravel::Result<()> {
    let t1 = WhatsappThread::find_or_fail(thread_1_id).await?;
    let t2 = WhatsappThread::find_or_fail(thread_2_id).await?;
    assert!(t1.opted_out_at.is_none() && t1.is_opted_in());
    assert!(t2.opted_out_at.is_none() && t2.is_opted_in());

    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(Some(firm_id)) & ActivityLog::action.eq("whatsapp.opt_in.recorded"))
        .order_by(ActivityLog::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(log.metadata["regrant"], json!(true));
    assert_eq!(log.metadata["evidence"], json!(evidence));
    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn media_download_enforces_vault_policy_logs_confidential_and_scrubs_unlinked_docs(
    app: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    let wa_only = seed_user_with_permission(firm.id, "WhatsappOnly", Some("whatsapp.gerir")).await?;
    let collab_with_wa = seed_user_with_permission(firm.id, "Collaborator", Some("whatsapp.gerir")).await?;
    let contact = seed_client(firm.id, "Lara Cofre", "11988884003").await?;
    let thread = seed_linked_thread(firm.id, contact.id, "5511988884003").await?;

    let doc = seed_unlinked_confidential_doc(firm.id).await?;
    let msg = seed_media_message(firm.id, thread.id, doc.id).await?;
    let url = format!("/erp/crm/whatsapp/{}/media/{}", thread.id, msg.id);

    app.get(&url).acting_as(&wa_only).await.assert_status(403);
    app.get(&url).acting_as(&collab_with_wa).await.assert_status(404);
    app.get(&url)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_download("WhatsApp - sigilo.png");

    let conf_logs = ConfidentialAccessLog::query()
        .filter(
            ConfidentialAccessLog::firm_id.eq(firm.id)
                & ConfidentialAccessLog::resource_id.eq(doc.id)
                & ConfidentialAccessLog::action.eq("download"),
        )
        .get()
        .await?;
    assert_eq!(conf_logs.len(), 1);

    retention::scrub_for_contact(firm.id, contact.id, true, "[erased]").await?;
    let erased_doc = VaultDocument::find_or_fail(doc.id).await?;
    assert!(
        erased_doc.erased_at.is_some(),
        "unlinked media doc must be erased on scrub"
    );
    Ok(())
}

async fn seed_unlinked_confidential_doc(firm_id: i64) -> laravel::Result<VaultDocument> {
    let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01".to_vec();
    let input = NewDocument {
        title: "WhatsApp - sigilo.png",
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    };
    let mut doc = vault::store_attachment_bytes(firm_id, input, png, Some("image/png")).await?;
    update!(doc {
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string()
    })
    .await?;
    Ok(doc)
}

async fn seed_media_message(firm_id: i64, thread_id: i64, doc_id: i64) -> laravel::Result<WhatsappMessage> {
    create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread_id,
        contact_id: None::<i64>,
        direction: "inbound",
        message_type: "media",
        sender_kind: "contact",
        body_encrypted: "[imagem]".to_string(),
        vault_document_id: Some(doc_id),
        media_mime_type: Some("image/png".to_string()),
        media_status: Some("stored".to_string()),
        event_timestamp: laravel::now().timestamp(),
        delivery_status: "received",
    })
    .await
}
