use app::jobs::GenerateLgpdExport;
use app::mail::PortalLoginCodeMail;
use app::models::contact_interaction::ContactInteraction;
use app::models::court_credential::CourtCredential;
use app::models::{
    Contact, DataSubjectRequest, DataSubjectRequestEvent, LegalCase, VaultDocument, WhatsappMessage, WhatsappThread,
};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use app::services::lgpd_requests::{self, export};
use app::services::portal;
use app::services::retention;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{find_zip_entry, setup_fixture};

#[laravel::test]
async fn export_package_excludes_sealed_credentials_and_expires_after_7_days(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Carlos Export",
        email: Some("carlos@exemplo.com.br".to_string()),
        phone: Some("11988887777".to_string()),
        contact_type: "client",
    })
    .await?;
    let other_contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Sigiloso Outro",
        email: Some("outro-cliente@exemplo.com.br".to_string()),
    })
    .await?;

    // Non-sealed case (included) & sealed case (excluded).
    let public_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Ação de Cobrança Pública",
    })
    .await?;
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Segredo Absoluto Família",
    })
    .await?;
    sealed_case.seal(f.admin_a.id).await?;

    // Court credential (must never appear in export).
    create!(CourtCredential {
        firm_id: f.firm_a.id,
        holder_user_id: Some(f.admin_a.id),
        portal_name: "TJSP",
        login: "SUPER_SECRET_LOGIN_TOKEN".to_string(),
        password: "SUPER_SECRET_PASSWORD".to_string(),
        notes: Some("Nota privilegiada interna".to_string()),
    })
    .await?;

    // Interaction + WhatsApp + Capture.
    create!(ContactInteraction {
        firm_id: f.firm_a.id,
        contact_id: contact.id,
        author_user_id: Some(f.admin_a.id),
        channel: Some("manual".to_string()),
        entry_point: Some("staff".to_string()),
        kind: "email".to_string(),
        direction: "entrada".to_string(),
        occurred_at: laravel::now().timestamp(),
        administrative: false,
        summary: Some("Contato solicitou cópia de dados.".to_string()),
    })
    .await?;

    let thread = create!(WhatsappThread {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        phone_hash: "hash-carlos-1".to_string(),
        phone_encrypted: "5511988887777".to_string(),
    })
    .await?;
    create!(WhatsappMessage {
        firm_id: f.firm_a.id,
        thread_id: thread.id,
        contact_id: Some(contact.id),
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Olá, gostaria dos meus dados.".to_string(),
        event_timestamp: laravel::now().timestamp(),
        delivery_status: "received".to_string(),
    })
    .await?;

    Box::pin(channel_capture::capture(
        f.firm_a.id,
        CaptureChannel::Manual,
        CaptureSender {
            contact_id: Some(contact.id),
            name: Some(contact.name.clone()),
            email: contact.email.clone(),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("manual".to_string()),
            external_id: Some("lgpd-export-test-1".to_string()),
            subject: Some("Atendimento inicial".to_string()),
            ..Default::default()
        },
    ))
    .await?;

    // Portal request + enqueue export.
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    let fake_queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    assert_eq!(req.export_status.as_deref(), Some("pending"));
    assert_eq!(fake_queue.pushed::<GenerateLgpdExport>().len(), 1);

    // Atomic & idempotent job execution.
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;

    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req.export_status.as_deref(), Some("ready"));
    let doc_id = req.export_vault_document_id.expect("vault doc");
    assert_eq!(
        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(f.firm_a.id) & VaultDocument::contact_id.eq(Some(contact.id)))
            .count()
            .await?,
        1
    );

    // Download via staff endpoint and inspect ZIP contents.
    let download_res = app
        .get(format!("/adm/lgpd/{}/exportar/download", req.id))
        .acting_as(&f.admin_a)
        .await;
    download_res.assert_ok();
    download_res.assert_header("content-type", "application/zip");
    download_res.assert_header("cache-control", "private, no-store");
    let zip_bytes = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    assert!(zip_bytes.starts_with(b"PK\x03\x04"));

    let json_text = find_zip_entry(&zip_bytes, "dados-titular.json").expect("dados-titular.json");
    let summary_text = find_zip_entry(&zip_bytes, "resumo-titular.txt").expect("resumo-titular.txt");

    assert!(json_text.contains("Carlos Export"));
    assert!(json_text.contains(&public_case.title));
    assert!(json_text.contains("Olá, gostaria dos meus dados."));
    assert!(summary_text.contains("RELATÓRIO DE DADOS PESSOAIS"));

    // Exclusions check!
    assert!(!json_text.contains("Segredo Absoluto Família"));
    assert!(!json_text.contains("SUPER_SECRET_LOGIN_TOKEN"));
    assert!(!json_text.contains("SUPER_SECRET_PASSWORD"));
    assert!(!json_text.contains(&other_contact.name));

    // Download was logged.
    assert!(
        DataSubjectRequestEvent::query()
            .filter(
                DataSubjectRequestEvent::request_id.eq(req.id)
                    & DataSubjectRequestEvent::event_type.eq("export_downloaded")
            )
            .exists()
            .await?
    );

    // Advance 8 days -> export link expired (410), and purge_expired erases Vault document.
    app.travel(8.days());
    app.get(format!("/adm/lgpd/{}/exportar/download", req.id))
        .acting_as(&f.admin_a)
        .await
        .assert_status(410);

    lgpd_requests::purge_expired(retention::today()?).await?;
    let erased_doc = VaultDocument::find_or_fail(doc_id).await?;
    assert!(erased_doc.erased_at.is_some());

    Ok(())
}

#[laravel::test]
async fn export_excludes_confidential_cases_and_obligations_linked_to_hidden_cases(
    _: Application,
) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Helena Export",
        email: Some("helena@exemplo.com.br".to_string()),
        contact_type: "client",
    })
    .await?;
    let normal = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Normal Visivel",
    })
    .await?;
    let confidential = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Confidencial Oculto",
    })
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Sigiloso Oculto",
    })
    .await?;
    let confidential_id = confidential.id;
    db::query!("UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = {confidential_id}")
        .update()
        .await?;
    let mut sealed = sealed;
    sealed.seal(f.admin_a.id).await?;

    for (case_id, title) in [
        (None, "Obrigacao Avulsa Visivel"),
        (Some(normal.id), "Obrigacao Caso Normal Visivel"),
        (Some(confidential.id), "Obrigacao Caso Confidencial Oculta"),
        (Some(sealed.id), "Obrigacao Caso Sigiloso Oculta"),
    ] {
        let firm_id = f.firm_a.id;
        let contact_id = contact.id;
        let encrypted = laravel::crypt::encrypt_string(title)?;
        db::query!(
            "INSERT INTO document_obligations (firm_id, kind, title_encrypted, legal_case_id, contact_id, due_on, series_start_on)
             VALUES ({firm_id}, 'validade_procuracao', {encrypted}, {case_id}, {contact_id}, '2027-01-10', '2027-01-10')"
        )
        .update()
        .await?;
    }

    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    let _queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    let zip_bytes = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    let json_text = find_zip_entry(&zip_bytes, "dados-titular.json").expect("dados-titular.json");

    assert!(json_text.contains("Caso Normal Visivel"));
    assert!(json_text.contains("Obrigacao Avulsa Visivel"));
    assert!(json_text.contains("Obrigacao Caso Normal Visivel"));
    assert!(!json_text.contains("Caso Confidencial Oculto"));
    assert!(!json_text.contains("Caso Sigiloso Oculto"));
    assert!(!json_text.contains("Obrigacao Caso Confidencial Oculta"));
    assert!(!json_text.contains("Obrigacao Caso Sigiloso Oculta"));

    Ok(())
}

#[laravel::test]
async fn export_rejects_terminal_and_processing_and_tombstones_previous_doc(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let mail = mail::fake();
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Export Double",
        email: Some("export-double@exemplo.com.br".to_string()),
    })
    .await?;

    portal::invite_contact(&f.firm_a, &contact, f.admin_a.id, None, None).await?;
    app.post("/portal/entrar")
        .form([("email", "export-double@exemplo.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    let sent = mail.sent::<PortalLoginCodeMail>();
    let magic_token = sent[0]
        .mailable()
        .magic_url
        .split("token=")
        .nth(1)
        .expect("token")
        .to_string();
    let login_res = app.get(format!("/portal/magic?token={magic_token}")).await;
    login_res.assert_redirect_to("/portal");

    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "acesso").await?;
    let _queue = queue::fake();

    // Simulate in-flight 'processing' state -> enqueue_export returns 409.
    db::query!("UPDATE data_subject_requests SET export_status = 'processing' WHERE id = {req.id}")
        .update()
        .await?;
    app.post(format!("/adm/lgpd/{}/exportar", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", req.revision.to_string())])
        .await
        .assert_status(409);

    // Reset to failed, enqueue and run export #1.
    db::query!("UPDATE data_subject_requests SET export_status = 'failed' WHERE id = {req.id}")
        .update()
        .await?;
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    let first_doc_id = req.export_vault_document_id.expect("first export doc");

    // Portal download carries cache-control: private, no-store.
    app.get(format!("/portal/meus-dados/{}/download", req.id))
        .with_cookies_from(&login_res)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store");

    // Re-enqueuing after 'ready' tombstones the previous Vault document!
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    assert!(req.export_vault_document_id.is_none());
    assert!(VaultDocument::find_or_fail(first_doc_id).await?.erased_at.is_some());

    // Terminal request rejects enqueue_export (422).
    let req = lgpd_requests::update_status(f.firm_a.id, req.id, f.admin_a.id, req.revision, "cancelada", None).await?;
    app.post(format!("/adm/lgpd/{}/exportar", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", req.revision.to_string())])
        .await
        .assert_status(422);

    Ok(())
}
