use std::sync::Arc;

use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::{Firm, User, VaultAccessLog, VaultDocument, WhatsappMessage, WhatsappThread};
use app::services::channel_capture;
use app::services::vault::MAX_DOCUMENT_BYTES;
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    app_with_whatsapp, connect_whatsapp, deliver_webhook, seed_client, seed_user_with_permission, webhook_payload,
};

fn sample_png() -> Vec<u8> {
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01".to_vec()
}

fn sample_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec()
}

fn media_webhook_payload(
    phone_number_id: &str,
    wamid: &str,
    from: &str,
    media_kind: &str,
    media_obj: serde_json::Value,
    ts: i64,
) -> Vec<u8> {
    let message = json!({
        "from": from,
        "id": wamid,
        "timestamp": ts.to_string(),
        "type": media_kind,
        media_kind: media_obj,
    });
    let value = json!({
        "messaging_product": "whatsapp",
        "metadata": { "display_phone_number": "+5511999990000", "phone_number_id": phone_number_id },
        "contacts": [{ "profile": { "name": "Cliente Media" }, "wa_id": from }],
        "messages": [message]
    });
    let change = json!({ "field": "messages", "value": value });
    let entry = json!({ "id": "waba-1", "changes": [change] });
    serde_json::to_vec(&json!({ "object": "whatsapp_business_account", "entry": [entry] })).unwrap()
}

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
async fn opt_in_endpoint_syncs_consent_and_enforces_rbac_and_tenancy(app: Application) -> laravel::Result<()> {
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let staff_a = seed_user_with_permission(firm_a.id, "Administrator", Some("whatsapp.gerir")).await?;
    let collab_a = seed_user_with_permission(firm_a.id, "Collaborator", None).await?;
    let contact_a = seed_client(firm_a.id, "Ana OptIn", "11988881001").await?;
    let contact_b = seed_client(firm_b.id, "Bruno Outro", "11988881002").await?;
    let thread_a = seed_linked_thread(firm_a.id, contact_a.id, "5511988881001").await?;
    let thread_b = seed_linked_thread(firm_b.id, contact_b.id, "5511988881002").await?;

    post_opt_in(&app, &collab_a, thread_a.id, json!({}))
        .await
        .assert_status(403);
    post_opt_in(&app, &staff_a, thread_b.id, json!({}))
        .await
        .assert_status(404);
    post_opt_in(
        &app,
        &staff_a,
        thread_a.id,
        json!({ "evidence": "Autorizou no atendimento presencial" }),
    )
    .await
    .assert_redirect();

    assert_active_whatsapp_consent(firm_a.id, contact_a.id, thread_a.id).await?;
    assert_mirror_opt_in_syncs_thread(firm_a.id, staff_a.id).await
}

async fn assert_active_whatsapp_consent(firm_id: i64, contact_id: i64, thread_id: i64) -> laravel::Result<()> {
    assert!(WhatsappThread::find_or_fail(thread_id).await?.is_opted_in());
    let consent = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(consent.status, "active");
    Ok(())
}

async fn assert_mirror_opt_in_syncs_thread(firm_id: i64, staff_id: i64) -> laravel::Result<()> {
    let contact_c = seed_client(firm_id, "Carla Sync", "11988881003").await?;
    let thread_c = seed_linked_thread(firm_id, contact_c.id, "5511988881003").await?;
    assert!(!thread_c.is_opted_in());
    channel_capture::mirror_whatsapp_opt_in(firm_id, contact_c.id, "whatsapp", Some(staff_id)).await?;
    assert!(WhatsappThread::find_or_fail(thread_c.id).await?.is_opted_in());
    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn template_endpoint_validates_catalog_opt_in_opt_out_and_regrant(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-tpl"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));

    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let staff_a = seed_user_with_permission(firm_a.id, "Administrator", Some("whatsapp.gerir")).await?;
    connect_whatsapp(firm_a.id, "waba-tpl", "pn-tpl", "tok-tpl", "verify-tpl").await?;

    let contact_a = seed_client(firm_a.id, "Daniel Modelo", "11988882001").await?;
    let contact_b = seed_client(firm_b.id, "Eva Outra", "11988882002").await?;
    let thread_a = seed_linked_thread(firm_a.id, contact_a.id, "5511988882001").await?;
    let thread_b = seed_linked_thread(firm_b.id, contact_b.id, "5511988882002").await?;

    post_template(&app, &staff_a, thread_b.id, "aviso_consulta", "pt_BR", &["20/12/2026"])
        .await
        .assert_status(404);
    post_template(&app, &staff_a, thread_a.id, "aviso_consulta", "pt_BR", &["20/12/2026"])
        .await
        .assert_status(422);

    post_opt_in(&app, &staff_a, thread_a.id, json!({}))
        .await
        .assert_redirect();
    assert_template_validation_and_send(&app, &fake_wa, firm_a.id, &staff_a, thread_a.id).await?;
    assert_opt_out_and_regrant_flow(&app, &fake_wa, &staff_a, thread_a.id).await
}

async fn assert_template_validation_and_send(
    app: &Application,
    fake_wa: &Arc<FakeWhatsappClient>,
    firm_id: i64,
    staff: &User,
    thread_id: i64,
) -> laravel::Result<()> {
    post_template(app, staff, thread_id, "promo_desconto", "pt_BR", &["50%"])
        .await
        .assert_status(422);
    post_template(app, staff, thread_id, "aviso_consulta", "en_US", &["20/12/2026"])
        .await
        .assert_status(422);
    post_template(app, staff, thread_id, "aviso_consulta", "pt_BR", &["20/12/2026 às 14h"])
        .await
        .assert_redirect();
    assert_eq!(fake_wa.sent_templates.lock().unwrap().len(), 1);
    let sent_msg = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::message_type.eq("template"))
        .first_or_fail()
        .await?;
    assert_eq!(sent_msg.template_name.as_deref(), Some("aviso_consulta"));
    Ok(())
}

async fn assert_opt_out_and_regrant_flow(
    app: &Application,
    fake_wa: &Arc<FakeWhatsappClient>,
    staff: &User,
    thread_id: i64,
) -> laravel::Result<()> {
    let optout_ts = laravel::now().timestamp().as_second() + 2;
    let optout_body = webhook_payload("pn-tpl", "wamid.parar.1", "5511988882001", "PARAR", optout_ts);
    deliver_webhook(app, optout_body).await;

    post_template(app, staff, thread_id, "aviso_consulta", "pt_BR", &["21/12/2026"])
        .await
        .assert_status(422);
    post_opt_in(app, staff, thread_id, json!({})).await.assert_status(422);

    post_opt_in(
        app,
        staff,
        thread_id,
        json!({ "regrant": true, "evidence": "Cliente solicitou reativação por e-mail" }),
    )
    .await
    .assert_redirect();
    post_template(app, staff, thread_id, "confirmacao_documento", "pt_BR", &["procuração"])
        .await
        .assert_redirect();
    assert_eq!(fake_wa.sent_templates.lock().unwrap().len(), 2);
    Ok(())
}

async fn post_opt_in(
    app: &Application,
    user: &User,
    thread_id: i64,
    payload: serde_json::Value,
) -> laravel::testing::TestResponse {
    app.post(format!("/erp/crm/whatsapp/{thread_id}/opt-in"))
        .acting_as(user)
        .json(payload)
        .await
}

#[laravel::test(app = app_with_whatsapp)]
async fn inbound_media_stores_in_vault_and_serves_with_firm_isolation(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-media"));
    fake_wa.stub_media("med-png-1", "image/png", sample_png());
    fake_wa.stub_media("med-pdf-1", "application/pdf", sample_pdf());
    fake_wa.stub_media("med-big-1", "application/pdf", vec![b'x'; MAX_DOCUMENT_BYTES + 1]);
    fake_wa.stub_media("med-spoof-1", "image/png", b"<html>spoofed</html>".to_vec());
    fake_wa.stub_media_error("med-err-1", "upstream timeout");
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));

    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let staff_a = seed_user_with_permission(firm_a.id, "Administrator", Some("whatsapp.gerir")).await?;
    let staff_b = seed_user_with_permission(firm_b.id, "Administrator", Some("whatsapp.gerir")).await?;
    let collab_a = seed_user_with_permission(firm_a.id, "Collaborator", None).await?;
    connect_whatsapp(firm_a.id, "waba-med", "pn-med", "tok-med", "verify-media").await?;
    let contact_a = seed_client(firm_a.id, "Fabio Anexo", "11988883001").await?;

    let now = laravel::now().timestamp().as_second();
    deliver_media_samples(&app, now).await;

    assert_valid_media_downloaded(&app, firm_a.id, contact_a.id, &staff_a, &staff_b, &collab_a).await?;
    assert_rejected_and_failed_media(firm_a.id).await
}

async fn deliver_media_samples(app: &Application, now: i64) {
    let cases = [
        (
            "wamid.med.png",
            "image",
            json!({ "id": "med-png-1", "mime_type": "image/png", "caption": "Foto RG" }),
            0,
        ),
        (
            "wamid.med.pdf",
            "document",
            json!({ "id": "med-pdf-1", "mime_type": "application/pdf", "filename": "contrato.pdf" }),
            1,
        ),
        (
            "wamid.med.big",
            "document",
            json!({ "id": "med-big-1", "mime_type": "application/pdf" }),
            2,
        ),
        (
            "wamid.med.spoof",
            "image",
            json!({ "id": "med-spoof-1", "mime_type": "image/png" }),
            3,
        ),
        (
            "wamid.med.err",
            "image",
            json!({ "id": "med-err-1", "mime_type": "image/png" }),
            4,
        ),
    ];
    for (wamid, kind, obj, offset) in cases {
        let body = media_webhook_payload("pn-med", wamid, "5511988883001", kind, obj, now + offset);
        deliver_webhook(app, body).await;
    }
}

async fn assert_valid_media_downloaded(
    app: &Application,
    firm_id: i64,
    contact_id: i64,
    staff_a: &User,
    staff_b: &User,
    collab_a: &User,
) -> laravel::Result<()> {
    let png_msg = find_message_by_wamid(firm_id, "wamid.med.png").await?;
    assert_eq!(png_msg.media_status.as_deref(), Some("stored"));
    assert_eq!(png_msg.media_mime_type.as_deref(), Some("image/png"));
    let doc_id = png_msg.vault_document_id.expect("vault_document_id set");
    let doc = VaultDocument::find_or_fail(doc_id).await?;
    assert_eq!(doc.firm_id, firm_id);
    assert_eq!(doc.contact_id, Some(contact_id));

    let pdf_msg = find_message_by_wamid(firm_id, "wamid.med.pdf").await?;
    assert_eq!(pdf_msg.media_status.as_deref(), Some("stored"));
    assert_eq!(pdf_msg.media_mime_type.as_deref(), Some("application/pdf"));

    let url = format!("/erp/crm/whatsapp/{}/media/{}", png_msg.thread_id, png_msg.id);
    app.get(&url).acting_as(collab_a).await.assert_status(403);
    app.get(&url).acting_as(staff_b).await.assert_status(404);

    let res = app.get(&url).acting_as(staff_a).await;
    res.assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "private, no-store");
    assert_eq!(app::services::vault::contents(&doc).await?, sample_png());

    assert_vault_download_logged(firm_id, doc_id).await?;
    assert_inertia_props(app, staff_a, png_msg.thread_id).await;
    Ok(())
}

async fn assert_vault_download_logged(firm_id: i64, doc_id: i64) -> laravel::Result<()> {
    let logs = VaultAccessLog::query()
        .filter(
            VaultAccessLog::firm_id.eq(firm_id)
                & VaultAccessLog::document_id.eq(doc_id)
                & VaultAccessLog::action.eq("download"),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    Ok(())
}

async fn assert_inertia_props(app: &Application, staff: &User, thread_id: i64) {
    let page = app.get(format!("/erp/crm/whatsapp/{thread_id}")).acting_as(staff).await;
    let inertia = page.assert_ok().assert_inertia();
    inertia.component("Erp/Crm/Whatsapp");
    let props = &inertia.page().props;
    assert!(props["templates"].as_array().is_some_and(|a| !a.is_empty()));
    assert_eq!(props["active_thread"]["opted_in"], json!(false));
    let msgs = props["messages"].as_array().expect("messages array");
    assert!(
        msgs.iter()
            .any(|m| m["media_status"] == json!("stored") && m["media_download_url"].is_string())
    );
}

async fn assert_rejected_and_failed_media(firm_id: i64) -> laravel::Result<()> {
    let big = find_message_by_wamid(firm_id, "wamid.med.big").await?;
    assert_eq!(big.media_status.as_deref(), Some("rejected"));
    assert!(big.vault_document_id.is_none());

    let spoof = find_message_by_wamid(firm_id, "wamid.med.spoof").await?;
    assert_eq!(spoof.media_status.as_deref(), Some("rejected"));
    assert!(spoof.vault_document_id.is_none());

    let err = find_message_by_wamid(firm_id, "wamid.med.err").await?;
    assert_eq!(err.media_status.as_deref(), Some("failed"));
    assert!(err.vault_document_id.is_none());
    Ok(())
}

async fn find_message_by_wamid(firm_id: i64, wamid: &str) -> laravel::Result<WhatsappMessage> {
    WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::wamid.eq(Some(wamid.to_string())))
        .first_or_fail()
        .await
}

async fn post_template(
    app: &Application,
    staff: &User,
    thread_id: i64,
    template_name: &str,
    language_code: &str,
    params: &[&str],
) -> laravel::testing::TestResponse {
    app.post(format!("/erp/crm/whatsapp/{thread_id}/template"))
        .acting_as(staff)
        .json(json!({
            "template_name": template_name,
            "language_code": language_code,
            "params": params,
        }))
        .await
}
