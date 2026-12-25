//! The client sees and downloads what they sent, and nothing else (#519).

use app::models::{DocumentRequirement, DocumentValidationResult, LEVEL_SIGILOSO, LegalCase, User, VaultDocument};
use app::services::ged;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{invite_contact, login_portal, minimal_pdf, release_case, request_document, setup_fixture, upload_file};

struct Sent {
    admin: User,
    legal_case: LegalCase,
    login: TestResponse,
    requirement_id: i64,
    document_id: i64,
    mail: MailFake,
}

/// A client who sent one file for one request.
async fn seed_sent_file(app: &Application) -> laravel::Result<Sent> {
    let (_, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(app, &admin, &contact).await;
    let login = login_portal(app, &mail, "ana@cliente.com.br").await;
    release_case(app, &admin, legal_case.id, true).await.assert_redirect();
    let requirement_id = Box::pin(request_document(app, &admin, &legal_case)).await?;
    upload_file(app, &login, requirement_id).await.assert_redirect();
    let document_id = DocumentRequirement::find_or_fail(requirement_id)
        .await?
        .vault_document_id
        .expect("stored file");
    Ok(Sent {
        admin,
        legal_case,
        login,
        requirement_id,
        document_id,
        mail,
    })
}

async fn download(app: &Application, login: &TestResponse, document_id: i64) -> TestResponse {
    app.get(format!("/portal/documentos/{document_id}/download"))
        .with_cookies_from(login)
        .await
}

/// The files the case page lists for the first request: id and status.
async fn listed_files(app: &Application, sent: &Sent) -> Vec<(i64, String)> {
    let page = app
        .get(format!("/portal/processos/{}", sent.legal_case.id))
        .with_cookies_from(&sent.login)
        .await;
    page.assert_ok();
    let page = page.assert_inertia();
    let files = page
        .prop("document_requests.0.own_files")
        .and_then(|files| files.as_array())
        .cloned()
        .expect("own_files");
    files
        .iter()
        .map(|file| {
            let status = file["status_label"].as_str().unwrap_or_default().to_owned();
            (file["id"].as_i64().unwrap_or_default(), status)
        })
        .collect()
}

#[laravel::test]
async fn clients_list_and_download_their_files_and_the_log_says_so(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let mut sent = Box::pin(seed_sent_file(&app)).await?;
    let files = listed_files(&app, &sent).await;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, sent.document_id);
    assert_ne!(files[0].1, "Substituído");

    let file = download(&app, &sent.login, sent.document_id).await;
    file.assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_download("Portal — Comprovante de residência.pdf");
    assert_eq!(file.bytes().as_ref(), minimal_pdf().as_slice());
    app.assert_database_has(
        "portal_audit_logs",
        json!({ "action": "portal.document.downloaded", "legal_case_id": sent.legal_case.id }),
    )
    .await;

    let mut requirement = DocumentRequirement::find_or_fail(sent.requirement_id).await?;
    update!(requirement {
        status: "recusado".to_owned()
    })
    .await?;
    upload_file(&app, &sent.login, sent.requirement_id)
        .await
        .assert_redirect();
    let files = listed_files(&app, &sent).await;
    assert_eq!(files.len(), 2, "newest first");
    assert_eq!(files[1], (sent.document_id, "Substituído".to_owned()));

    release_case(&app, &sent.admin, sent.legal_case.id, false)
        .await
        .assert_redirect();
    download(&app, &sent.login, sent.document_id).await.assert_status(404);
    update!(sent.legal_case { portal_enabled: true }).await?;
    download(&app, &sent.login, sent.document_id).await.assert_ok();
    Ok(())
}

/// A document staff stored for the same client and case, linked to the client's request.
async fn attach_firm_document(sent: &Sent) -> laravel::Result<i64> {
    let document = vault::store_bytes(
        sent.legal_case.firm_id,
        NewDocument {
            title: "Parecer interno",
            kind: "other",
            legal_case_id: Some(sent.legal_case.id),
            contact_id: sent.legal_case.contact_id,
            uploaded_by_id: Some(sent.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\nparecer\n%%EOF\n".to_vec(),
    )
    .await?;
    let mut requirement = DocumentRequirement::find_or_fail(sent.requirement_id).await?;
    update!(requirement {
        vault_document_id: Some(document.id)
    })
    .await?;
    Ok(document.id)
}

#[laravel::test]
async fn a_document_of_the_firm_never_reaches_the_client(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let firm_document = Box::pin(attach_firm_document(&sent)).await?;
    download(&app, &sent.login, firm_document).await.assert_status(404);
    let listed: Vec<i64> = listed_files(&app, &sent).await.into_iter().map(|file| file.0).collect();
    assert_eq!(listed, [sent.document_id]);

    // Staff made the client's own file secret: the levels of the Vault hold here too.
    db::query!("UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = {sent.document_id}")
        .update()
        .await?;
    download(&app, &sent.login, sent.document_id).await.assert_status(404);
    assert!(listed_files(&app, &sent).await.is_empty());
    Ok(())
}

#[laravel::test]
async fn only_the_sender_can_download_a_file(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let other = create!(app::models::Contact::factory() {
        firm_id: sent.legal_case.firm_id,
        name: "Bruno Outro Cliente",
        email: Some("bruno@cliente.com.br".to_string()),
    })
    .await?;
    invite_contact(&app, &sent.admin, &other).await;
    let other_login = login_portal(&app, &sent.mail, "bruno@cliente.com.br").await;
    download(&app, &other_login, sent.document_id).await.assert_status(404);
    download(&app, &sent.login, 999_999).await.assert_status(404);

    let document = VaultDocument::find_or_fail(sent.document_id).await?;
    app.post(format!(
        "/erp/crm/contacts/{}/portal/suspender",
        document.contact_id.expect("client")
    ))
    .acting_as(&sent.admin)
    .await
    .assert_redirect();
    download(&app, &sent.login, sent.document_id)
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}

/// The client gets back what they sent, never a version the firm made of it.
#[laravel::test]
async fn a_later_version_of_the_firm_stays_in_the_firm_and_a_deleted_file_is_gone(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let mut document = VaultDocument::find_or_fail(sent.document_id).await?;
    let annotated = b"%PDF-1.4\nanotado pelo escritorio\n%%EOF\n".to_vec();
    let (firm_id, admin_id) = (document.firm_id, sent.admin.id);
    ged::upload_new_version(
        firm_id,
        document.id,
        admin_id,
        document.revision,
        annotated.clone(),
        None,
    )
    .await?;
    let file = download(&app, &sent.login, document.id).await;
    file.assert_ok();
    assert_eq!(file.bytes().as_ref(), minimal_pdf().as_slice());

    document = VaultDocument::find_or_fail(document.id).await?;
    vault::soft_delete(admin_id, &mut document).await?;
    download(&app, &sent.login, document.id).await.assert_status(404);
    assert!(listed_files(&app, &sent).await.is_empty());
    Ok(())
}

#[path = "../../database/migrations/2026_12_25_005220_link_client_uploads_to_requests.rs"]
mod upload_link_migration;

/// Uploads from before the column are found through the portal's log; a document of the firm is not.
#[laravel::test]
async fn the_migration_links_uploads_made_before_it(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let firm_document = Box::pin(attach_firm_document(&sent)).await?;
    db::transaction(async |tx| {
        tx.query("ALTER TABLE vault_documents DROP COLUMN portal_requirement_id")
            .statement()
            .await?;
        upload_link_migration::migrate(tx).await
    })
    .await?;
    let upload = VaultDocument::find_or_fail(sent.document_id).await?;
    assert_eq!(upload.portal_requirement_id, Some(sent.requirement_id));
    let firm_document = VaultDocument::find_or_fail(firm_document).await?;
    assert_eq!(firm_document.portal_requirement_id, None);
    Ok(())
}

/// The check of an upload with the AI off leaves a finding staff can read (#519: they saw the ciphertext).
#[laravel::test]
async fn the_finding_of_an_upload_with_the_ai_off_is_readable(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let finding = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(sent.requirement_id))
        .first_or_fail()
        .await?;
    let issues: Vec<String> = serde_json::from_str(finding.issues_json_encrypted.as_str())?;
    let summary = finding.summary_encrypted.as_ref().map(|text| text.as_str().to_owned());
    for text in issues.iter().chain(summary.iter()) {
        assert!(!text.starts_with("eyJ"), "{text}");
    }
    Ok(())
}

#[laravel::test]
async fn a_secret_document_keeps_a_neutral_name(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let sent = Box::pin(seed_sent_file(&app)).await?;
    let mut document = VaultDocument::find_or_fail(sent.document_id).await?;
    update!(document {
        confidentiality_level: LEVEL_SIGILOSO.to_string()
    })
    .await?;
    download(&app, &sent.login, sent.document_id)
        .await
        .assert_ok()
        .assert_download(&format!("documento-{}.pdf", sent.document_id));
    Ok(())
}
